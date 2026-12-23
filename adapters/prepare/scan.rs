//! Stream the title's shader archives into a bounded pool. No image mapping,
//! execution, settings writes, or saves. The total becomes known only at EOF.
use std::collections::HashSet;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use larp_gpu::dayline_prepare::{Outcome, Preparation};

use crate::shader::MAX_FILE;
#[cfg(test)]
use crate::shader::sources;
mod discovery;

#[derive(Default)]
struct Stats {
    done: usize,
    skipped: usize,
    pipelines: usize,
    failed: usize,
    total: Option<usize>,
}

impl Stats {
    fn record(&mut self, result: Outcome) {
        self.done += 1;
        match result {
            Outcome::Skipped => self.skipped += 1,
            Outcome::Translated => {}
            Outcome::Checked(true) => self.pipelines += 1,
            Outcome::Checked(false) => self.failed += 1,
        }
        if self.total.is_some() {
            self.progress();
        }
    }

    fn progress(&self) {
        if let Some(total) = self.total {
            println!("PROGRESS {}/{total}", self.done);
            let _ = std::io::stdout().flush();
        }
    }
}

pub fn run(path: PathBuf) -> Result<()> {
    let root = path.canonicalize()?;
    ensure!(root.is_dir(), "Expected a game directory");
    let cfg = larp_core::Config::load()?;
    let settings = crate::title_settings_file(&cfg)
        .unwrap_or_else(|| cfg.data_dir.join("7952987A/settings.ini"));
    let _ = crate::run::menu_choices_from_settings(&settings, None, None);
    let cache = cfg.cache_subdir("shaders")?;
    let output = cfg.effective_cache_dir().canonicalize()?;
    ensure!(
        root != output,
        "Game and cache directories must be different"
    );
    crate::open_shader_replacements()?;
    let prep = Preparation::open(cache.clone())?;
    println!("cache_dir    {}", cache.display());
    println!("containers   scanning for shaders");
    let _ = std::io::stdout().flush();

    let mut seen = HashSet::new();
    let mut unreadable = 0usize;
    let mut files = 0usize;
    let mut last = Instant::now();
    let stats = Mutex::new(Stats::default());
    let snapshot = || stats.lock().unwrap_or_else(|e| e.into_inner());
    std::thread::scope(|scope| -> Result<()> {
        // A rendezvous channel never buffers large decompressed containers.
        // Drop the producer's receiver so an exhausted worker pool unblocks it.
        let (send, recv) = mpsc::sync_channel::<(Vec<u8>, blake3::Hash)>(0);
        let recv = Arc::new(Mutex::new(recv));
        for _ in 0..prep.workers() {
            let recv = recv.clone();
            let prep = &prep;
            std::thread::Builder::new()
                .stack_size(8 << 20)
                .spawn_scoped(scope, move || {
                    loop {
                        let job = recv.lock().unwrap_or_else(|e| e.into_inner()).recv();
                        let Ok((bytes, hash)) = job else { break };
                        let result = prep.prepare(&bytes, hash);
                        snapshot().record(result);
                    }
                })?;
        }
        drop(recv);
        let mut report = |files, unique| {
            if last.elapsed() >= Duration::from_secs(1) {
                let processed = snapshot().done;
                println!(
                    "containers   scanning for shaders (files scanned: {files}, unique shaders: {unique}, processed: {processed})"
                );
                let _ = std::io::stdout().flush();
                last = Instant::now();
            }
        };
        let walk = walkdir::WalkDir::new(&root).into_iter().filter_entry(|e| {
            !e.file_type().is_dir()
                || !e
                    .path()
                    .as_os_str()
                    .eq_ignore_ascii_case(output.as_os_str())
        });
        for entry in walk {
            let Ok(entry) = entry else {
                unreadable += 1;
                continue;
            };
            if !entry.file_type().is_file() {
                continue;
            }
            files += 1;
            let mut stopped = false;
            let read = discovery::visit(entry.path(), |bytes| {
                let hash = blake3::hash(&bytes);
                if seen.insert(hash) {
                    stopped = prep.check_writes().is_err()
                        || send.send((bytes.into_owned(), hash)).is_err();
                }
                report(files, seen.len());
                !stopped
            });
            prep.check_writes()?;
            ensure!(!stopped, "Shader preparation workers stopped");
            if let Err(error) = read {
                if error.kind() == std::io::ErrorKind::OutOfMemory {
                    return Err(error.into());
                }
                unreadable += 1;
            }
            report(files, seen.len());
        }
        let mut stats = snapshot();
        stats.total = Some(seen.len());
        stats.progress();
        Ok(())
    })?;
    prep.check_writes()?;
    let s = snapshot();
    let (hits, misses) = prep.counts();
    let total = seen.len();
    let ok = s.done - s.skipped;
    ensure!(
        s.done == total && hits + misses == ok as u64,
        "Shader cache unavailable or preparation incomplete"
    );
    if s.failed > 0 {
        eprintln!(
            "Shader preparation: {} pipeline checks failed. These pipelines may need to compile during play.",
            s.failed
        );
    }
    println!(
        "prepared     {ok}/{total} shaders ({hits} cached, {misses} newly translated, {} pipelines, {} skipped, {} failed pipelines, {unreadable} unreadable inputs)",
        s.pipelines, s.skipped, s.failed
    );
    Ok(())
}
