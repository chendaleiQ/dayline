// The CLI is a separate process. Do not create a game window, a game
// device wrapper, a save slot, or a synthetic draw just to start this list.
static DAYLINE_OFFLINE: AtomicBool = AtomicBool::new(false);
static DAYLINE_SUBMITTED: AtomicU64 = AtomicU64::new(0);
static DAYLINE_UNAVAILABLE: AtomicU64 = AtomicU64::new(0);

static DAYLINE_SEED: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

pub(super) fn dayline_history() -> Option<&'static std::path::PathBuf> {
    DAYLINE_SEED.get().or_else(super::blobs::dir)
}

pub fn dayline_pipelines() -> Result<(), &'static str> {
    let dir = super::blobs::dir().ok_or("pipeline cache unavailable")?;
    let history = dir.join("created-pipelines.bin");
    let empty = match history.metadata() {
        Ok(meta) if meta.is_file() => meta.len() <= 8,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
        _ => return Err("cannot read pipeline history"),
    };
    if empty {
        let Some(seed) = std::env::var_os("UNIFIED_PSO_SEED").map(std::path::PathBuf::from)
            .filter(|path| path.is_absolute()) else {
            println!("DAYLINE_NO_HISTORY");
            return Ok(());
        };
        DAYLINE_SEED.set(seed).map_err(|_| "pipeline replay already started")?;
        let name = std::env::var("UNIFIED_PSO_SEED_NAME").unwrap_or_default();
        println!("DAYLINE_SEED {name}");
    }
    let dir = dayline_history().ok_or("pipeline history unavailable")?;
    if !dir.join("created-shaders.bin").is_file() {
        return Err("incomplete pipeline history");
    }
    DAYLINE_OFFLINE.store(true, Ordering::Relaxed);
    /* shader writes */
    crate::host::host().ok_or("no gameplay graphics device")?;
    crate::descriptor::host::probe_view_limit();
    /* submit */
    let total = DAYLINE_SUBMITTED.load(Ordering::Relaxed);
    let missing = DAYLINE_UNAVAILABLE.load(Ordering::Relaxed);
    if total == 0 {
        return Err("no usable pipeline history");
    }
    loop {
        let left = WAITING.load(Ordering::Acquire);
        println!("DAYLINE_PSO {}/{}", total.saturating_sub(left), total);
        let _ = std::io::Write::flush(&mut std::io::stdout());
        if left == 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(350));
    }
    // Drain queued blob writes and publish the manifest, as on game exit.
    super::save_pipeline_cache();
    /* check writes */
    let made = super::blobs::MADE.load(Ordering::Relaxed);
    let loaded = super::blobs::LOADED.load(Ordering::Relaxed);
    let reused = super::blobs::PASSED_OVER.load(Ordering::Relaxed);
    println!("DAYLINE_DRAINED {total} {made} {loaded} {reused} {missing}");
    Ok(())
}
