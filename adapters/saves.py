"""A shared XGameSave root, without sharing per-core settings or storage."""
from .renderer.apply import once

SAVES = '''std::env::var_os("UNIFIED_SAVES_DIR")
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .unwrap_or_else(|| self.storage.with_file_name("saves"))'''

# The engines clean up abandoned .new versions when reading a container.
# Retain the lock in the game process even if the launcher exits abnormally.
LOCK = '''
    let _dayline_guard = if let Some(path) = std::env::var_os("UNIFIED_SAVES_DIR") {
        let dir = std::path::PathBuf::from(path);
        anyhow::ensure!(dir.is_absolute() && dir.file_name() == Some(std::ffi::OsStr::new("saves")),
                        "invalid Dayline save path");
        let file = std::fs::File::options().read(true).write(true).create(true).truncate(false)
            .open(dir.with_file_name("saves.lock"))?;
        file.try_lock().map_err(|_| anyhow::anyhow!("another Dayline core is using these saves"))?;
        Some(file)
    } else {
        None
    };'''


def apply(name, tree):
    kovak = name == 'kovak'
    hle = tree / ('engine/services/src' if kovak else 'crates/larp-hle/src')
    run = tree / ('runtime/src/run.rs' if kovak else 'apps/larp/src/run.rs')
    runtime = hle / 'runtime.rs'
    if 'runtime::title().saves()' not in (hle / 'modules/xgamesave.rs').read_text(encoding='utf-8'):
        raise ValueError(f'New XGameSave entry point: {name}')
    text = runtime.read_text(encoding='utf-8')
    runtime.write_text(once(text, 'self.storage.with_file_name("saves")', SAVES), encoding='utf-8')
    cfg = '    let cfg = ' + ('kovak' if kovak else 'larp') + '_core::Config::load()?;'
    run.write_text(once(run.read_text(encoding='utf-8'), cfg, cfg + LOCK), encoding='utf-8')
