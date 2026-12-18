//! Built-in engines use one XGameSave tree, but retain private INIs, local
//! storage, mods and graphics caches. Never merge containers between histories.
use crate::{
    engine::{Core, Host},
    files::{self, TITLE, folder, plain},
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

#[derive(Serialize)]
pub struct Choice {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    modified: u64,
    bytes: u64,
    #[serde(skip)]
    digest: [u8; 32],
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub save_choices: Vec<Choice>,
    pub has_saves: bool,
    pub migrated_from: Option<String>,
    pub save_error: Option<String>,
}

pub fn data(home: &Path, core: &Core) -> PathBuf {
    if core.expected.is_none() {
        home.join("shared/data")
    } else {
        core.data(home)
    }
}

pub struct SaveGuard(File);

impl Drop for SaveGuard {
    fn drop(&mut self) {
        // Release explicitly before an immediate re-open. File close alone can
        // defer the unlock, e.g. while another thread is spawning a process.
        let _ = self.0.unlock();
    }
}

pub fn lock(data: &Path) -> Result<SaveGuard> {
    let path = folder(&folder(data)?.join(TITLE))?.join("saves.lock");
    if path.try_exists()? {
        ensure!(plain(&path)?.is_file(), "存档锁文件异常");
    }
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    file.try_lock()
        .context("其他核心正在使用存档，请退出游戏后重试")?;
    Ok(SaveGuard(file))
}

// Empty user and service directories are created simply by opening a
// provider. They must not hide a real save in another core.
pub fn has_files(root: &Path) -> Result<bool> {
    if !root.try_exists()? {
        return Ok(false);
    }
    let mut dirs = vec![root.to_owned()];
    let mut entries = 0;
    while let Some(dir) = dirs.pop() {
        ensure!(plain(&dir)?.is_dir(), "存档目录异常");
        for entry in fs::read_dir(dir)? {
            entries += 1;
            ensure!(entries <= 20000, "存档文件过多");
            let path = entry?.path();
            if plain(&path)?.is_file() {
                return Ok(true);
            }
            dirs.push(path);
        }
    }
    Ok(false)
}

pub fn has_data(data: &Path) -> Result<bool> {
    has_files(&data.join(TITLE).join("saves"))
}

fn fingerprint(root: &Path) -> Result<([u8; 32], u64, u64)> {
    let mut hash = Sha256::new();
    let mut todo = vec![root.to_owned()];
    let (mut entries, mut bytes, mut modified) = (0, 0u64, 0);
    while let Some(path) = todo.pop() {
        let meta = plain(&path)?;
        if meta.is_dir() {
            let mut children = vec![];
            for child in fs::read_dir(path)? {
                entries += 1;
                ensure!(entries <= 20000, "存档文件过多");
                children.push(child?.path());
            }
            children.sort();
            todo.extend(children);
        } else {
            let name = path.strip_prefix(root)?.as_os_str().as_encoded_bytes();
            hash.update((name.len() as u64).to_le_bytes());
            hash.update(name);
            hash.update(meta.len().to_le_bytes());
            ensure!(meta.len() <= (2u64 << 30) - bytes, "存档总量过大");
            let copied = std::io::copy(&mut File::open(&path)?, &mut hash)?;
            ensure!(copied == meta.len(), "存档正在变化，请退出游戏后重试");
            bytes += copied;
            modified = modified.max(
                meta.modified()?
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs(),
            );
        }
    }
    Ok((hash.finalize().into(), bytes, modified))
}

fn sources(host: &Host) -> Result<Vec<Choice>> {
    let mut choices: Vec<Choice> = Vec::new();
    for src in host.cores().into_iter().filter(|c| c.expected.is_none()) {
        let path = src.data(&host.home);
        if !has_data(&path)? {
            continue;
        }
        plain(&path)?;
        plain(&path.join(TITLE))?;
        let (digest, bytes, modified) = fingerprint(&path.join(TITLE).join("saves"))?;
        if bytes == 0 {
            continue;
        }
        if let Some(same) = choices.iter_mut().find(|c| c.digest == digest) {
            same.name.push_str(" / ");
            same.name.push_str(&src.name);
            same.modified = same.modified.max(modified);
        } else {
            choices.push(Choice {
                id: src.id,
                name: src.name,
                path,
                modified,
                bytes,
                digest,
            });
        }
    }
    choices.sort_by_key(|c| std::cmp::Reverse(c.modified));
    Ok(choices)
}

fn adopt(data: &Path, choice: &Choice) -> Result<()> {
    files::import_checked(&choice.path, data, |staged| {
        ensure!(
            fingerprint(staged)?.0 == choice.digest,
            "旧存档在复制期间发生变化，未切换进度"
        );
        Ok(())
    })?;
    // Do not bring back an old snapshot after the player deliberately
    // removes every slot from the new location.
    crate::model::write(&data.join("migrated-from"), choice.id.as_bytes())
}

pub fn state(host: &Host, core: &Core, running: bool) -> Result<State> {
    let data = data(&host.home, core);
    let mut state = State::default();
    if running || core.expected.is_some() {
        state.has_saves = has_data(&data)?;
        return Ok(state);
    }
    let _guard = lock(&data)?;
    state.has_saves = has_data(&data)?;
    if state.has_saves || data.join("migrated-from").try_exists()? {
        return Ok(state);
    }
    let mut list = sources(host)?;
    if list.len() == 1 {
        let choice = list.remove(0);
        adopt(&data, &choice)?;
        state.has_saves = true;
        state.migrated_from = Some(choice.name);
    } else {
        state.save_choices = list;
    }
    Ok(state)
}

pub fn ready(host: &Host, core: &Core) -> Result<PathBuf> {
    let state = state(host, core, false)?;
    ensure!(
        state.save_choices.is_empty(),
        "发现多份进度，请先在存档管理中选择共享存档"
    );
    Ok(data(&host.home, core))
}

pub fn source(host: &Host, core: &Core, id: &str, select: bool) -> Result<PathBuf> {
    ensure!(core.expected.is_none(), "本地核心使用独立存档");
    let data = data(&host.home, core);
    let _guard = lock(&data)?;
    ensure!(
        !has_data(&data)? && !data.join("migrated-from").try_exists()?,
        "已有共享存档，未做覆盖"
    );
    let choice = sources(host)?
        .into_iter()
        .find(|item| item.id == id)
        .context("找不到这份旧进度，请重新选择")?;
    if select {
        adopt(&data, &choice)?;
    }
    Ok(choice.path)
}
