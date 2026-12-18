use crate::{
    engine::{self, Host},
    files,
    model::{self, Config},
    plugins,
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
    #[cfg(windows)]
    _panel: Option<crate::bogdy_window::Companion>,
    child: Child,
    log: PathBuf,
    changes: PathBuf,
    offset: u64,
    closing: Option<std::time::Instant>,
    base: String,
    mirror: Option<crate::mirror::Mirror>,
}
pub struct Session {
    pub host: Host,
    pub config: Config,
    playing: Option<Running>,
    pub updating: bool,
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
    mods_dir: PathBuf,
    automatic: bool,
}
#[derive(Serialize)]
pub struct Status {
    pub running: bool,
    logs: Vec<String>,
    revision: u64,
}

impl Session {
    pub fn new(host: Host) -> Result<Self> {
        let config = Config::load(&host.home)?;
        host.core(&config)?;
        Ok(Self {
            host,
            config,
            playing: None,
            updating: false,
            last_log: None,
            revision: 0,
            messages: vec![],
        })
    }
    pub fn bootstrap(&self) -> Result<Bootstrap> {
        let core = self.host.core(&self.config)?;
        Ok(Bootstrap {
            config: self.config.clone(),
            cores: self.host.cores(),
            data_dir: core.data(&self.host.home),
            mods_dir: self.host.home.join("plugins"),
            automatic: crate::update::automatic(&self.host.home),
            plugins: {
                let mut items = plugins::list(&self.host.root, &self.host.home, &core.base)?;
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
    pub fn idle(&self) -> Result<()> {
        ensure!(!self.updating, "即将更新，请稍后再试");
        ensure!(!self.running(), "请先退出游戏，游戏中可用 F10 调整设置");
        Ok(())
    }
    pub fn save(&mut self, config: Config) -> Result<()> {
        self.idle()?;
        self.host.core(&config)?;
        config.save(&self.host.home)?;
        self.config = config;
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
        #[cfg(windows)]
        let panel = if plan.mirror.is_some() {
            match crate::bogdy_window::Companion::open(
                child.id(),
                &plan.changes.with_file_name("menu.tsv"),
                self.config.theme == "light",
            ) {
                Ok(handle) => Some(handle),
                Err(error) => {
                    self.messages
                        .push(format!("Dayline 菜单不可用，保留原生 F10，{error:#}"));
                    None
                }
            }
        } else {
            None
        };
        self.playing = Some(Running {
            #[cfg(windows)]
            _panel: panel,
            child,
            log: plan.log,
            changes: plan.changes,
            offset: 0,
            closing: None,
            base: plan.base,
            mirror: plan.mirror,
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
            let merge_native = active.mirror.is_some() && exit.is_some_and(|s| s.success());
            if len == 0 && !merge_native {
                return Ok(());
            }
            let mut next = self.config.clone();
            let mut changed = false;
            let mut controls = false;
            for line in String::from_utf8_lossy(&bytes[..len]).lines() {
                match model::apply_record(&mut next, &active.base, line) {
                    Ok(ok) => {
                        changed |= ok;
                        if let Some(mirror) = &mut active.mirror
                            && let Some((id, _)) = line.split_once('\t')
                        {
                            mirror.protect(id);
                            controls |= ok
                                && model::catalog()
                                    .iter()
                                    .find(|r| r.id == id)
                                    .and_then(|r| r.maps.get("bogdy"))
                                    .is_some_and(|m| m.file == "controls");
                        }
                    }
                    Err(e) => self.messages.push(format!("已忽略无效菜单更改，{e}")),
                }
            }
            if let Some(mirror) = &active.mirror {
                if controls && exit.is_none() {
                    mirror.sync_controls(&next)?;
                }
                if merge_native {
                    changed |= mirror.apply(&mut next)?;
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
            logs,
            revision: self.revision,
        }
    }
    pub fn path(&self, kind: &str) -> Result<PathBuf> {
        let home = &self.host.home;
        let core = self.host.core(&self.config)?;
        let target = match kind {
            "data" => core.data(home),
            "mods" => home.join("plugins"),
            "logs" => home.join("logs"),
            "backups" => home.join("backups").join(&core.id),
            _ => anyhow::bail!("无法打开未知目录"),
        };
        files::folder(&target)
    }
}
