//! One offline core process at a time. No game launch, downloads, or cache
//! sharing between cores. The selected profile stays unchanged throughout.
use crate::{
    engine::{self, Host, Preparation},
    model::Config,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    collections::VecDeque,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    process::Child,
    time::Instant,
};

#[derive(Clone, Default, Serialize)]
pub struct Progress {
    pub active: bool,
    current: usize,
    total: usize,
    core: String,
    pub stage: String,
    done: u64,
    count: u64,
    elapsed: u64,
    pub results: Vec<String>,
    stopping: bool,
}

#[derive(Default)]
struct Report {
    prepared: Option<(u64, u64)>,
    rejected: u64,
    unreadable: u64,
    history: Option<[u64; 5]>,
    first_run: bool,
}

fn ratio(value: &str) -> Option<(u64, u64)> {
    let (a, b) = value.split_once('/')?;
    let (done, total) = (a.parse().ok()?, b.parse().ok()?);
    (done <= total && total > 0).then_some((done, total))
}

impl Report {
    fn parse(&mut self, line: &str, p: &mut Progress) {
        let mut words = line.split_ascii_whitespace();
        match words.next() {
            Some("containers") => {
                if let Some((_, data)) = line.split_once("processed: ")
                    && let Ok(done) = data.trim_end_matches(')').parse()
                {
                    p.done = done;
                }
            }
            Some("PROGRESS" | "DAYLINE_PSO") => {
                if let Some((done, count)) = words.next().and_then(ratio) {
                    p.count = count;
                    p.done = done;
                }
            }
            Some("prepared") => {
                let Some(value) = words.next().and_then(ratio) else {
                    return;
                };
                if words.next() != Some("shaders") {
                    return;
                }
                self.prepared = Some(value);
                for field in line.split(", ") {
                    if let Some(n) = field
                        .trim_end_matches(')')
                        .strip_suffix(" unreadable inputs")
                    {
                        self.unreadable = n.parse().unwrap_or_default();
                    }
                }
            }
            Some("Shader") if line.contains("pipeline checks failed") => {
                self.rejected = words.nth(1).and_then(|s| s.parse().ok()).unwrap_or(1);
            }
            Some("DAYLINE_NO_HISTORY") => self.first_run = true,
            Some("DAYLINE_DRAINED") => {
                if let Ok(nums) = words.map(str::parse).collect::<Result<Vec<u64>, _>>() {
                    self.history = nums.try_into().ok();
                }
            }
            _ => {}
        }
    }
}

struct Worker {
    child: Child,
    pass: Preparation,
    offset: u64,
    log: PathBuf,
    began: Instant,
}
impl Worker {
    // Preserve incomplete lines across ticks. Cap work per tick so even a
    // noisy driver cannot block the launcher or its cancel button.
    fn read(&mut self, report: &mut Report, p: &mut Progress, exited: bool) -> Result<bool> {
        let mut file = File::open(&self.log)?;
        file.seek(SeekFrom::Start(self.offset))?;
        let mut buf = Vec::new();
        const LIMIT: u64 = 256 * 1024;
        file.take(LIMIT).read_to_end(&mut buf)?;
        let full = buf.len() as u64 == LIMIT;
        let n = if exited && !full {
            buf.len()
        } else {
            buf.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1)
        };
        self.offset += if full && n == 0 { LIMIT } else { n as u64 };
        for line in String::from_utf8_lossy(&buf[..n]).lines() {
            let before = p.count;
            report.parse(line, p);
            if before == 0 && p.count > 0 && self.pass == Preparation::Shaders {
                self.began = Instant::now();
                p.stage = "正在准备着色器".into();
            }
        }
        p.elapsed = self.began.elapsed().as_secs();
        Ok(!full)
    }
}

pub struct Task {
    pub progress: Progress,
    config: Config,
    queue: VecDeque<(String, String)>,
    worker: Option<Worker>,
    report: Report,
    incomplete: bool,
}

impl Task {
    pub fn start(host: &Host, cfg: &Config, all: bool) -> Result<Self> {
        cfg.validate()?;
        engine::validate_game(&cfg.game_dir)?;
        let queue: VecDeque<_> = host
            .cores()
            .into_iter()
            .filter(|c| c.expected.is_none() && (all || c.id == cfg.core))
            .map(|c| (c.id, c.name))
            .collect();
        ensure!(!queue.is_empty(), "预编译仅支持内置核心");
        let mut task = Self {
            progress: Progress {
                active: true,
                total: queue.len(),
                ..Progress::default()
            },
            config: cfg.clone(),
            queue,
            worker: None,
            report: Report::default(),
            incomplete: false,
        };
        task.next(host);
        Ok(task)
    }
    pub fn log(&self) -> Option<&PathBuf> {
        self.worker.as_ref().map(|w| &w.log)
    }
    fn spawn(&mut self, host: &Host, pass: Preparation) -> Result<()> {
        let mut plan = engine::command(host, &self.config, Some(pass))?;
        let child = plan.cmd.spawn().context("无法启动预编译程序")?;
        self.worker = Some(Worker {
            child,
            pass,
            offset: 0,
            log: plan.log,
            began: Instant::now(),
        });
        let p = &mut self.progress;
        p.stage = match pass {
            Preparation::Shaders => "正在扫描游戏文件",
            Preparation::Pipelines => "正在准备本机记录的管线",
        }
        .into();
        (p.done, p.count, p.elapsed) = (0, 0, 0);
        Ok(())
    }
    fn result(&mut self, text: &str) {
        self.progress
            .results
            .push(format!("{} · {text}", self.progress.core));
    }
    fn next(&mut self, host: &Host) {
        while let Some((id, name)) = self.queue.pop_front() {
            self.config.core = id;
            self.progress.current += 1;
            self.progress.core = name;
            self.report = Report::default();
            match self.spawn(host, Preparation::Shaders) {
                Ok(()) => return,
                Err(error) => {
                    self.incomplete = true;
                    self.result(&format!("未启动，{error}"));
                }
            }
        }
        self.progress.active = false;
        self.progress.stage = if self.incomplete {
            "预编译结束，有未完成项目"
        } else {
            "预编译完成"
        }
        .into();
    }
    pub fn cancel(&mut self) -> Result<()> {
        if let Some(worker) = &mut self.worker {
            if worker.child.try_wait()?.is_none()
                && let Err(e) = worker.child.kill()
                && worker.child.try_wait()?.is_none()
            {
                return Err(e).context("无法停止预编译");
            }
            self.progress.stopping = true;
            self.progress.stage = "正在停止预编译".into();
            self.queue.clear();
        }
        Ok(())
    }
    fn advance(&mut self, host: &Host, pass: Preparation) -> Result<bool> {
        let (ok, total) = self.report.prepared.context("未找到有效着色器")?;
        ensure!(ok > 0, "没有可用的着色器");
        if pass == Preparation::Shaders {
            self.spawn(host, Preparation::Pipelines)?;
            return Ok(false);
        }
        let mut summary = format!("着色器 {ok}/{total}");
        if self.report.first_run {
            summary.push_str("，暂无历史管线，进入游戏后记录");
        } else {
            let [submitted, made, loaded, reused, missing] =
                self.report.history.context("未收到管线完成结果")?;
            ensure!(submitted > 0, "没有可用的历史管线");
            summary.push_str(&format!(
                "，管线新编译 {made}，复用 {}",
                loaded.saturating_add(reused)
            ));
            if missing > 0 || made.saturating_add(loaded).saturating_add(reused) == 0 {
                self.incomplete = true;
                summary.push_str("，部分记录不可用");
            }
        }
        if self.report.rejected > 0 || self.report.unreadable > 0 || ok < total {
            summary.push_str("，部分需游戏内处理");
        }
        self.result(&summary);
        Ok(true)
    }
    pub fn poll(&mut self, host: &Host) -> Result<()> {
        let Some(worker) = &mut self.worker else {
            return Ok(());
        };
        let exit = worker.child.try_wait()?;
        let read = worker.read(&mut self.report, &mut self.progress, exit.is_some());
        let Some(status) = exit else {
            return read.map(|_| ());
        };
        if matches!(read, Ok(false)) && !self.progress.stopping {
            return Ok(());
        }
        let pass = worker.pass;
        self.worker = None;
        if self.progress.stopping {
            self.progress.active = false;
            self.progress.stopping = false;
            self.progress.stage = "已取消预编译".into();
            return Ok(());
        }
        let result = read.and_then(|_| {
            ensure!(status.success(), "核心异常退出，请查看运行日志");
            self.advance(host, pass)
        });
        match result {
            Ok(false) => return Ok(()),
            Err(e) => {
                self.incomplete = true;
                let step = if pass == Preparation::Shaders {
                    "着色器"
                } else {
                    "历史管线"
                };
                self.result(&format!("{step}未完成，{e}"));
            }
            Ok(true) => {}
        }
        self.next(host);
        Ok(())
    }
}
