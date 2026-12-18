use super::*;
use crate::files;
use std::{collections::HashSet, fs::File, io};

const FILES: &[&str] = &[
    "dayline.exe",
    "WebView2Loader.dll",
    "README.md",
    "THIRD-PARTY.md",
    "LICENSE",
];
const TREES: &[&str] = &["cores", "plugins", "licenses"];

// ZIP names use '/' even on Windows. Reject drive prefixes, alternate data
// streams, Windows aliases, and files outside the release's distribution tree.
fn allowed(name: &str) -> bool {
    if FILES.contains(&name) {
        return true;
    }
    let Some((root, rest)) = name.split_once('/') else {
        return false;
    };
    TREES.contains(&root)
        && rest.split('/').all(|part| {
            let base = part
                .split('.')
                .next()
                .unwrap_or("")
                .trim_end()
                .to_ascii_lowercase();
            !part.is_empty()
                && !part.starts_with('.')
                && !part.ends_with(['.', ' '])
                && part
                    .chars()
                    .all(|ch| ch.is_alphanumeric() || "_ .+()@-".contains(ch))
                && !matches!(
                    base.as_str(),
                    "con"
                        | "prn"
                        | "aux"
                        | "nul"
                        | "data"
                        | "sessions"
                        | "saves"
                        | "backups"
                        | "runtimes"
                        | "7952987a"
                )
                && !["com", "lpt"].iter().any(|p| {
                    base.strip_prefix(p)
                        .is_some_and(|s| s.chars().count() == 1 && s.chars().all(char::is_numeric))
                })
        })
}

pub(super) fn extract(file: File, root: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(file)?;
    ensure!((1..=20000).contains(&zip.len()), "更新包文件数量异常");
    let mut left = 4u64 << 30;
    let mut names = HashSet::new();
    for i in 0..zip.len() {
        let entry = zip.by_index(i)?;
        let name = entry.name();
        ensure!(
            entry.is_file()
                && !entry.is_symlink()
                && allowed(name)
                && names.insert(name.to_lowercase()),
            "更新包文件路径异常"
        );
        let size = entry.size();
        ensure!((1..=left).contains(&size), "解压大小异常");
        left -= size;
        let path = root.join(name);
        files::folder(path.parent().context("无效路径")?)?;
        // Replace the directory entry itself, never truncate a user's hard link.
        let mut temp = tempfile::NamedTempFile::new_in(root)?;
        ensure!(
            io::copy(&mut entry.take(size + 1), &mut temp)? == size,
            "更新文件不完整"
        );
        temp.persist(path)?;
    }
    ensure!(
        FILES.iter().all(|n| names.contains(&n.to_lowercase())),
        "更新包缺失启动器文件"
    );
    Ok(())
}

// Use the same rollback boundary for ZIP overlay and silent NSIS. Snapshot
// only distribution files. Local runtimes, settings, games and saves live outside it.
// copy_tree also rejects junctions/symlinks before any payload file is touched.
pub(super) fn install(root: &Path, work: &Path, action: impl FnOnce() -> Result<()>) -> Result<()> {
    let backup = work.join("backup");
    fs::create_dir(&backup)?;
    let names = FILES.iter().chain(TREES).chain(["Uninstall.exe"].iter());
    for &name in names.clone() {
        let src = root.join(name);
        if !src.try_exists()? {
            ensure!(fs::symlink_metadata(&src).is_err(), "更新目录包含无效链接");
            continue;
        }
        let dest = backup.join(name);
        if TREES.contains(&name) {
            files::copy_tree(&src, &dest, 4 << 30)?;
        } else {
            ensure!(files::plain(&src)?.is_file(), "更新目标不是文件");
            fs::copy(&src, dest)?;
        }
    }
    if let Err(error) = action() {
        let failed = work.join("failed");
        fs::create_dir(&failed)?;
        for &name in names {
            let target = root.join(name);
            let saved = backup.join(name);
            if target.try_exists()? {
                fs::rename(&target, failed.join(name))?;
            }
            if saved.try_exists()? {
                fs::rename(saved, &target)?;
            }
        }
        fs::remove_dir_all(failed)?;
        fs::remove_dir_all(backup)?;
        anyhow::bail!("更新失败，已恢复原程序。{error:#}");
    }
    fs::remove_dir_all(backup)?;
    Ok(())
}
