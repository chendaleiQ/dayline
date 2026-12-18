use crate::{
    engine::{self, Host},
    files,
    model::{self, Config},
    plugins, precompile,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    process::Child,
};

struct Running {
    child: Child,
    log: PathBuf,
    changes: PathBuf,
    offset: u64,
    closing: Option<std::time::Instant>,
    base: String,
}
pub struct Session {
    pub host: Host,
    pub config: Config,
    playing: Option<Running>,
    preparation: Option<precompile::Task>,
    pub updating: bool,
    pub downloading: bool,
    last_log: Option<PathBuf>,
    revision: u64,
    messages: Vec<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    config: Config,
    cores: Vec<engine::Core>,
    plugins: Vec<plugins::Plugin>,
    data_dir: PathBuf,
    shared_saves: bool,
    #[serde(flatten)]
    progress: crate::saves::State,
    mods_dir: PathBuf,
    previous_saves: Vec<PathBuf>,
    automatic: bool,
}
#[derive(Serialize)]
pub struct Status {
    pub running: bool,
    precompile: Option<precompile::Progress>,
    logs: Vec<String>,
    revision: u64,
}

impl Session {
    pub fn new(host: Host) -> Result<Self> {
        let mut config = Config::load(&host.home)?;
        // Do not touch the old session directory or rewrite files at startup.
        if config.core == "bogdy"
            || host
                .extra
                .iter()
                .any(|e| e.base == "bogdy" && e.id().as_ref() == Some(&config.core))
        {
            config.core = "vodka".into();
        }
        config.plugins.remove("bogdymenu");
        host.core(&config)?;
        Ok(Self {
            host,
            config,
            playing: None,
            preparation: None,
            updating: false,
            downloading: false,
            last_log: None,
            revision: 0,
            messages: vec![],
        })
    }
    pub fn bootstrap(&self) -> Result<Bootstrap> {
        let core = self.host.core(&self.config)?;
        // Offer old progress only when the current slot is empty. Only
        // recognised historical IDs may contribute a path, never user input.
        let data_dir = crate::saves::data(&self.host.home, &core);
        let progress =
            crate::saves::state(&self.host, &core, self.running()).unwrap_or_else(|error| {
                crate::saves::State {
                    save_error: Some(format!("暂时无法读取存档，{error:#}")),
                    ..Default::default()
                }
            });
        let previous_saves = if progress.has_saves
            || !progress.save_choices.is_empty()
            || progress.save_error.is_some()
        {
            Vec::new()
        } else {
            let local = self
                .host
                .extra
                .iter()
                .filter(|e| e.base == "bogdy")
                .filter_map(|e| e.id());
            std::iter::once("bogdy".to_string())
                .chain(local)
                .map(|id| self.host.home.join("sessions").join(id).join("data"))
                .filter(|path| crate::saves::has_data(path).unwrap_or(false))
                .collect()
        };
        Ok(Bootstrap {
            config: self.config.clone(),
            cores: self.host.cores(),
            data_dir,
            shared_saves: core.expected.is_none(),
            progress,
            previous_saves,
            mods_dir: self.host.home.join("plugins"),
            automatic: crate::update::automatic(&self.host.home),
            plugins: {
                let mut items = plugins::list(&self.host.root, &self.host.home)?;
                if !core.managed_mods {
                    for item in &mut items {
                        item.compatible = false;
                    }
                }
                items
            },
        })
    }
    pub fn running(&self) -> bool {
        self.playing.is_some()
    }
    pub fn compiling(&self) -> bool {
        self.preparation.as_ref().is_some_and(|t| t.progress.active)
    }
    pub fn start_precompile(&mut self, all: bool) -> Result<Status> {
        self.idle()?;
        self.preparation = Some(precompile::Task::start(&self.host, &self.config, all)?);
        self.last_log = None;
        self.messages.clear();
        Ok(self.status())
    }
    pub fn cancel_precompile(&mut self) -> Result<Status> {
        if let Some(task) = &mut self.preparation {
            task.cancel()?;
        }
        Ok(self.status())
    }
    pub fn idle(&self) -> Result<()> {
        ensure!(!self.compiling(), "请等预编译完成或先取消");
        ensure!(!self.downloading, "正在下载更新，请完成或取消后再试");
        ensure!(!self.updating, "即将更新，请稍后再试");
        ensure!(!self.running(), "请先退出游戏，游戏中可用 F10 调整设置");
        Ok(())
    }
    pub fn save(&mut self, config: Config) -> Result<()> {
        self.idle()?;
        self.host.core(&config)?;
        config.save(&self.host.home)?;
        self.config = config;
        self.preparation = None;
        Ok(())
    }
    pub fn play(&mut self, config: Config) -> Result<()> {
        self.idle()?;
        self.host.core(&config)?;
        let mut plan = engine::prepare(&self.host, &config)?;
        self.save(config)?;
        let child = plan
            .cmd
            .spawn()
            .context("无法启动核心，请检查文件完整性及运行库")?;
        self.last_log = Some(plan.log.clone());
        self.messages = vec![format!("已启动 {} · PID {}", plan.base, child.id())];
        if !plan.skipped.is_empty() {
            self.messages.push(format!(
                "已保留但当前核心未应用的设置：{}",
                plan.skipped.join("、")
            ));
        }
        self.playing = Some(Running {
            child,
            log: plan.log,
            changes: plan.changes,
            offset: 0,
            closing: None,
            base: plan.base,
        });
        Ok(())
    }
    // A second request after a grace period may offer an explicit force-quit.
    pub fn stop(&mut self, force: bool) -> Result<bool> {
        if let Some(active) = &mut self.playing
            && active.child.try_wait()?.is_none()
        {
            if active
                .closing
                .is_some_and(|since| since.elapsed().as_secs() >= 10)
            {
                if !force {
                    return Ok(true);
                }
                active.child.kill()?;
                active.child.wait()?;
            } else {
                #[cfg(windows)]
                crate::desktop::close_game(active.child.id())?;
                active.closing.get_or_insert_with(std::time::Instant::now);
            }
        }
        self.poll()?;
        Ok(false)
    }
    pub fn poll(&mut self) -> Result<()> {
        if let Some(task) = self.preparation.as_mut().filter(|t| t.progress.active) {
            self.last_log = task.log().cloned();
            task.poll(&self.host)?;
            if !task.progress.active {
                self.messages.extend(task.progress.results.clone());
                self.messages.push(task.progress.stage.clone());
            }
            return Ok(());
        }
        let Some(active) = self.playing.as_mut() else {
            return Ok(());
        };
        let exit = active.child.try_wait()?;
        let result = (|| -> Result<()> {
            let mut f = fs::File::open(&active.changes)?;
            f.seek(SeekFrom::Start(active.offset))?;
            let mut bytes = Vec::new();
            f.take(256 << 10).read_to_end(&mut bytes)?;
            let len = bytes
                .iter()
                .rposition(|&b| b == b'\n')
                .map_or(0, |end| end + 1);
            ensure!(len > 0 || bytes.len() < 256 << 10, "菜单同步文件异常");
            if len == 0 {
                return Ok(());
            }
            let mut next = self.config.clone();
            let mut changed = false;
            for line in String::from_utf8_lossy(&bytes[..len]).lines() {
                match model::apply_record(&mut next, &active.base, line) {
                    Ok(ok) => changed |= ok,
                    Err(e) => self.messages.push(format!("已忽略无效菜单更改，{e}")),
                }
            }
            if changed {
                next.save(&self.host.home)?;
                self.config = next;
                self.revision += 1;
            }
            active.offset += len as u64;
            Ok(())
        })();
        if let Some(status) = exit {
            self.messages.push(format!("游戏已退出，{status}"));
            self.playing = None;
        }
        result
    }
    pub fn record_error(&mut self, message: String) {
        if self.messages.last() != Some(&message) {
            self.messages.push(message)
        }
    }
    pub fn status(&mut self) -> Status {
        let mut logs = self.messages.clone();
        if let Some(path) = self
            .playing
            .as_ref()
            .map(|p| &p.log)
            .or_else(|| self.preparation.as_ref().and_then(|t| t.log()))
            .or(self.last_log.as_ref())
            && let Ok(mut f) = fs::File::open(path)
        {
            let size = f.metadata().map(|m| m.len()).unwrap_or_default();
            let _ = f.seek(SeekFrom::Start(size.saturating_sub(32768)));
            let mut buf = Vec::new();
            let _ = f.take(32768).read_to_end(&mut buf);
            logs.extend(
                String::from_utf8_lossy(&buf)
                    .lines()
                    .rev()
                    .take(100)
                    .map(str::to_string)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev(),
            );
        }
        Status {
            running: self.running(),
            precompile: self.preparation.as_ref().map(|task| task.progress.clone()),
            logs,
            revision: self.revision,
        }
    }
    pub fn path(&self, kind: &str) -> Result<PathBuf> {
        let home = &self.host.home;
        let core = self.host.core(&self.config)?;
        let target = match kind {
            "data" => crate::saves::data(home, &core),
            "mods" => home.join("plugins"),
            "logs" => home.join("logs"),
            "history" if core.expected.is_none() => home.join("backups"),
            "backups" => home.join("backups").join(if core.expected.is_none() {
                "shared"
            } else {
                &core.id
            }),
            _ => anyhow::bail!("无法打开未知目录"),
        };
        files::folder(&target)
    }
}
