// The CLI is a separate process. Do not create a game window, a game
// device wrapper, a save slot, or a synthetic draw just to start this list.
static DAYLINE_OFFLINE: AtomicBool = AtomicBool::new(false);
static DAYLINE_SUBMITTED: AtomicU64 = AtomicU64::new(0);
static DAYLINE_UNAVAILABLE: AtomicU64 = AtomicU64::new(0);

pub fn dayline_pipelines() -> Result<(), &'static str> {
    let dir = super::blobs::dir().ok_or("pipeline cache unavailable")?;
    if !dir.join("created-pipelines.bin").try_exists().map_err(|_| "cannot read pipeline history")? {
        println!("DAYLINE_NO_HISTORY");
        return Ok(());
    }
    if !dir.join("created-shaders.bin").is_file() {
        return Err("incomplete pipeline history");
    }
    crate::host::host().ok_or("no gameplay graphics device")?;
    crate::descriptor::host::probe_view_limit();
    DAYLINE_OFFLINE.store(true, Ordering::Relaxed);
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
    let made = super::blobs::MADE.load(Ordering::Relaxed);
    let loaded = super::blobs::LOADED.load(Ordering::Relaxed);
    let reused = super::blobs::PASSED_OVER.load(Ordering::Relaxed);
    println!("DAYLINE_DRAINED {total} {made} {loaded} {reused} {missing}");
    Ok(())
}
