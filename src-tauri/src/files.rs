use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
pub const TITLE: &str = "7952987A";
pub fn stamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

pub fn plain(path: &Path) -> Result<fs::Metadata> {
    let meta =
        fs::symlink_metadata(path).with_context(|| format!("无法读取 {}", path.display()))?;
    ensure!(
        !meta.is_symlink() && (meta.is_file() || meta.is_dir()),
        "不支持链接或特殊文件 {}",
        path.display()
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "不能使用重解析点 {}",
            path.display()
        );
    }
    Ok(meta)
}
pub fn folder(path: &Path) -> Result<PathBuf> {
    fs::create_dir_all(path)?;
    ensure!(plain(path)?.is_dir(), "需要目录");
    Ok(path.to_owned())
}
pub fn copy_tree(from: &Path, to: &Path, limit: u64) -> Result<u64> {
    ensure!(plain(from)?.is_dir(), "请选择文件夹");
    let source = from.canonicalize()?;
    folder(to)?;
    ensure!(
        !to.canonicalize()?.starts_with(&source),
        "不能复制到源文件夹中"
    );
    let mut pending = vec![(source, to.to_owned())];
    let mut size = 0;
    let mut count = 0;
    while let Some((dir, dest)) = pending.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let src = entry.path();
            let path = dest.join(entry.file_name());
            let meta = plain(&src)?;
            count += 1;
            ensure!(count <= 20000, "文件过多");
            if meta.is_dir() {
                fs::create_dir(&path)?;
                pending.push((src, path));
            } else {
                ensure!(meta.len() <= limit - size, "文件总量超过限制");
                size += meta.len();
                ensure!(!path.try_exists()?, "同名文件冲突");
                fs::copy(&src, path)?;
            }
        }
    }
    Ok(size)
}
pub fn import_saves(source: &Path, data: &Path) -> Result<()> {
    let from = source.join(TITLE).join("saves");
    ensure!(
        source.is_absolute() && from.is_dir(),
        "请选择含有 7952987A/saves 的 data 文件夹"
    );
    plain(&source.join(TITLE))?;
    let title = folder(&data.join(TITLE))?;
    let saves = title.join("saves");
    if saves.try_exists()? {
        plain(&saves)?;
        ensure!(
            fs::read_dir(&saves)?.next().is_none(),
            "当前核心已有存档，已保留原进度"
        );
    }
    let tmp = tempfile::tempdir_in(&title)?;
    let staged = tmp.path().join("saves");
    ensure!(copy_tree(&from, &staged, 2 << 30)? > 0, "没有可导入的存档");
    if saves.try_exists()? {
        fs::remove_dir(&saves)?;
    }
    fs::rename(staged, saves)?;
    Ok(())
}
pub fn backup(data: &Path, backups: &Path) -> Result<PathBuf> {
    let from = data.join(TITLE).join("saves");
    ensure!(from.is_dir(), "当前核心还没有存档");
    plain(&data.join(TITLE))?;
    folder(backups)?;
    let tmp = tempfile::tempdir_in(backups)?;
    let staged = tmp.path().join("data");
    ensure!(
        copy_tree(&from, &staged.join(TITLE).join("saves"), 2 << 30)? > 0,
        "存档为空"
    );
    let dest = backups.join(stamp().to_string());
    fs::rename(staged, &dest)?;
    Ok(dest)
}
