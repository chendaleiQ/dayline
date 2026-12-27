//! Select a local source of creation records for an empty built-in core.
//! Driver blobs and writes always belong to the destination core.
use crate::{
    engine::{Core, Host, specs},
    files::plain,
};
use std::{
    fs::{File, Metadata},
    io::{self, Read},
    path::{Path, PathBuf},
};

const PIPELINES: &str = "created-pipelines.bin";
const SHADERS: &str = "created-shaders.bin";

// Missing paths are normal on first launch. An inaccessible path, link
// (including a dangling one) or Windows reparse point must not count as empty.
fn metadata(path: &Path) -> anyhow::Result<Option<Metadata>> {
    match plain(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(e)
            if e.downcast_ref::<io::Error>()
                .is_some_and(|e| e.kind() == io::ErrorKind::NotFound) =>
        {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

fn directory(host: &Host, id: &str) -> Option<PathBuf> {
    let mut dir = host.home.clone();
    let cache = if host.amd { "cache-amd" } else { "cache" };
    for part in ["sessions", id, cache, "pipelines"] {
        dir.push(part);
        if metadata(&dir).ok()?.is_some_and(|m| !m.is_dir()) {
            return None;
        }
    }
    Some(dir)
}

// Read only the magic and first length, never allocate a disk-supplied
// record size. The core validates record contents and any trailing records.
fn size(path: &Path, magic: &[u8; 8]) -> Option<u64> {
    if !plain(path).ok()?.is_file() {
        return None;
    }
    let mut file = File::open(path).ok()?;
    let mut header = [0; 12];
    file.read_exact(&mut header).ok()?;
    let first = u32::from_le_bytes(header[8..].try_into().ok()?);
    let len = file.metadata().ok()?.len();
    (&header[..8] == magic && first > 0 && 12 + u64::from(first) <= len).then_some(len)
}

pub(crate) fn select(host: &Host, core: &Core) -> Option<(PathBuf, String)> {
    if !core.precompilable()
        || !specs().iter().any(|s| !s.prebuilt && s.id == core.id)
        || !plain(&host.home).ok()?.is_dir()
    {
        return None;
    }
    let own = directory(host, &core.id)?;
    for name in [PIPELINES, SHADERS] {
        if let Some(m) = metadata(&own.join(name)).ok()?
            && (!m.is_file() || (name == PIPELINES && m.len() > 8))
        {
            // Even damaged non-empty local history belongs to the native reader.
            return None;
        }
    }
    specs()
        .iter()
        .filter(|s| !s.prebuilt && s.id != core.id)
        .filter_map(|s| {
            let dir = directory(host, &s.id)?;
            if metadata(&dir.join("quad-pipelines.txt"))
                .ok()?
                .is_some_and(|m| !m.is_file())
            {
                return None;
            }
            let pipelines = size(&dir.join(PIPELINES), b"VICPSOS1")?;
            let shaders = size(&dir.join(SHADERS), b"VICPSHD1")?;
            Some(((pipelines, shaders), dir, &s.id))
        })
        .max_by_key(|(sizes, _, _)| *sizes)
        .map(|(_, dir, id)| (dir, id.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn pair(dir: &Path, len: u32) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        for (name, magic) in [(PIPELINES, b"VICPSOS1"), (SHADERS, b"VICPSHD1")] {
            let mut bytes = magic.to_vec();
            bytes.extend(len.to_le_bytes());
            bytes.resize(12 + len as usize, 1);
            fs::write(dir.join(name), bytes)?;
        }
        Ok(())
    }

    #[test]
    fn selects_largest_builtin_pair_for_same_gpu_without_writing() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut host = Host::new(tmp.path().join("app"), tmp.path().join("home"), true)?;
        let mut target = host.core(&Default::default())?;
        let own = directory(&host, &target.id).unwrap();
        let larp = directory(&host, "larp").unwrap();
        let kovak = directory(&host, "kovak").unwrap();
        pair(&directory(&host, "local-123456789abcdef0").unwrap(), 100)?;
        pair(&larp, 16)?;
        pair(&kovak, 32)?;
        assert_eq!(
            select(&host, &target),
            Some((kovak.clone(), "kovak".into()))
        );
        fs::remove_file(kovak.join(SHADERS))?;
        assert_eq!(select(&host, &target), Some((larp, "larp".into())));
        assert!(!own.exists());
        host.amd = false;
        assert_eq!(select(&host, &target), None);
        host.amd = true;
        fs::create_dir_all(&own)?;
        fs::write(own.join(PIPELINES), b"VICPSOS1")?;
        assert!(select(&host, &target).is_some());
        assert_eq!(fs::read(own.join(PIPELINES))?, b"VICPSOS1");
        fs::write(own.join(PIPELINES), b"damaged local history")?;
        assert_eq!(select(&host, &target), None);
        pair(&own, 1)?;
        assert_eq!(select(&host, &target), None);
        target.expected = Some("external".into());
        target.id = "local-deadbeefdeadbeef".into();
        assert_eq!(select(&host, &target), None);
        Ok(())
    }

    #[test]
    fn skips_incomplete_or_wrong_format_records() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let host = Host::new(tmp.path().join("app"), tmp.path().join("home"), false)?;
        let target = host.core(&Default::default())?;
        let dir = directory(&host, "larp").unwrap();
        for name in [PIPELINES, SHADERS] {
            pair(&dir, 1)?;
            let path = dir.join(name);
            let valid = fs::read(&path)?;
            fs::remove_file(&path)?;
            assert_eq!(select(&host, &target), None);
            for len in [8, 11, 12] {
                fs::write(&path, &valid[..len])?;
                assert_eq!(select(&host, &target), None);
            }
            let mut damaged = valid;
            for length in [0u32, u32::MAX] {
                damaged[8..12].copy_from_slice(&length.to_le_bytes());
                fs::write(&path, &damaged)?;
                assert_eq!(select(&host, &target), None);
            }
            damaged[8..12].copy_from_slice(&1u32.to_le_bytes());
            damaged[0] = 0;
            fs::write(&path, &damaged)?;
            assert_eq!(select(&host, &target), None);
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn rejects_linked_files_and_ancestors() -> anyhow::Result<()> {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir()?;
        let host = Host::new(tmp.path().join("app"), tmp.path().join("home"), false)?;
        let target = host.core(&Default::default())?;
        let dir = directory(&host, "larp").unwrap();
        let outside = tmp.path().join("other");
        pair(&outside.join("pipelines"), 8)?;
        fs::create_dir_all(dir.parent().unwrap().parent().unwrap())?;
        symlink(&outside, dir.parent().unwrap())?;
        assert_eq!(select(&host, &target), None);
        fs::remove_file(dir.parent().unwrap())?;
        pair(&dir, 8)?;
        fs::remove_file(dir.join(SHADERS))?;
        symlink(outside.join("pipelines").join(SHADERS), dir.join(SHADERS))?;
        assert_eq!(select(&host, &target), None);
        pair(&directory(&host, "kovak").unwrap(), 8)?;
        let own = directory(&host, &target.id).unwrap();
        fs::create_dir_all(&own)?;
        for name in [PIPELINES, SHADERS] {
            symlink(tmp.path().join("missing"), own.join(name))?;
            assert_eq!(select(&host, &target), None);
            fs::remove_file(own.join(name))?;
        }
        Ok(())
    }
}
