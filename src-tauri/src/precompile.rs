//! One offline core process at a time. No game launch, downloads, or cache
//! blob sharing. A missing history can use another built-in core’s recipes.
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
    checks_incomplete: bool,
    unreadable: u64,
    history: Option<[u64; 5]>,
    first_run: bool,
    seed: Option<&'static str>,
    cache_warn: bool,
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
                    if done == count && line.starts_with("DAYLINE_PSO ") && !p.stopping {
                        p.stage = "正在保存管线缓存".into();
                    }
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
            Some("Shader")
                if line.contains("pipeline checks failed")
                    || line.contains("pipeline checks deferred")
                    || line.contains("pipeline checks unsupported") =>
            {
                self.checks_incomplete = true;
            }
            Some("DAYLINE_NO_HISTORY") => self.first_run = true,
            Some("DAYLINE_SEED") => {
                self.seed = match words.next() {
                    Some("vodka") => Some("VODKA"),
                    Some("larp") => Some("LARP"),
                    Some("kovak") => Some("Kovak"),
                    _ => None,
                };
            }
            Some("DAYLINE_CACHE_WARN") => self.cache_warn = true,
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
    no_history: usize,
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
            no_history: 0,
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
        let mut line = format!("{} · {text}", self.progress.core);
        if let Some(source) = self.report.seed {
            line.push_str(&format!("，采用本机 {source} 记录"));
        }
        if self.report.cache_warn {
            self.incomplete = true;
            line.push_str("，缓存未完整保存");
        }
        self.progress.results.push(line);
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
        } else if self.no_history == self.progress.total {
            "仅完成着色器预编译"
        } else if self.no_history > 0 {
            "部分核心暂无管线记录"
        } else {
            "本机已知管线预编译完成"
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
            if let Err(e) = self.spawn(host, Preparation::Pipelines) {
                self.incomplete = true;
                self.result(&format!("着色器 {ok}/{total}，历史管线未启动，{e}"));
                return Ok(true);
            }
            return Ok(false);
        }
        let mut summary = format!("着色器 {ok}/{total}");
        if self.report.first_run {
            self.no_history += 1;
            summary.push_str("，暂无历史管线，进游戏后记录");
        } else {
            let [submitted, made, loaded, reused, missing] =
                self.report.history.context("未收到管线完成结果")?;
            ensure!(submitted > 0, "没有可用的历史管线");
            let cached = loaded.saturating_add(reused);
            summary.push_str(&format!("，管线新建 {made}，复用 {cached}"));
            if missing > 0 {
                self.incomplete = true;
                summary.push_str(&format!("，{missing} 条记录不可用"));
            }
            // Some cores count submissions before deduplication. A gap
            // does not establish how many pipelines failed to compile.
            if made.saturating_add(cached) < submitted {
                self.incomplete = true;
                summary.push_str("，部分管线结果未确认");
            }
        }
        if self.report.checks_incomplete || self.report.unreadable > 0 || ok < total {
            self.incomplete = true;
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
            if self.report.cache_warn {
                self.result("已取消");
            }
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
                if pass == Preparation::Pipelines
                    && let Some((ok, total)) = self.report.prepared
                {
                    self.result(&format!("着色器 {ok}/{total}，历史管线未完成，{e}"));
                } else {
                    self.result(&format!("着色器未完成，{e}"));
                }
            }
            Ok(true) => {}
        }
        self.next(host);
        Ok(())
    }
}
