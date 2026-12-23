"""Give offline replay time to persist PSOs and report incomplete caches."""
from .renderer.apply import once


def apply(name, tree):
    if name not in ('larp', 'vodka', 'kovak'):
        raise ValueError(name)
    src = tree / ('engine/renderer/src' if name == 'kovak' else 'crates/larp-gpu/src')
    make = src / 'pipeline/make.rs'
    blobs = src / 'pipeline/blobs.rs'
    replay = once(make.read_text(encoding='utf-8'), 'static DAYLINE_OFFLINE:',
                  'pub(super) static DAYLINE_OFFLINE:')
    replay = once(replay, '    super::save_pipeline_cache();', '''    super::save_pipeline_cache();
    if super::blobs::dayline_cache_incomplete() {
        println!("DAYLINE_CACHE_WARN");
    }''')

    # Keep each engine's own writer barrier and shutdown order. Replace only
    # its exit deadline, leaving the live compiler's backpressure unchanged.
    code = blobs.read_text(encoding='utf-8')
    wait = {
        'larp': 'began.elapsed() < Duration::from_secs(2)',
        'vodka': 'pub(crate) fn end() {\n    flush(Duration::from_secs(2));',
        'kovak': 'done.wait_timeout_while(held, Duration::from_secs(2),',
    }[name]
    code = once(code, wait, wait.replace('Duration::from_secs(2)', 'dayline_writer_limit()'))
    for message in ('pipeline creations: the list for the next start is not saved',
                    'pipeline warm manifest: not saved'):
        warn = f'tracing::warn!(error = %e, "{message}")'
        code = once(code, f'Some(Err(e)) => {warn},', f'''Some(Err(e)) => {{
            DAYLINE_SAVE_FAILED.store(true, Relaxed);
            {warn};
        }}''')

    if name == 'larp':
        dropped = 'skipped_full()'
        code = once(code, '            keep_in(store, queue, cap, name, blob, replace);',
                    '''            if keep_in(store, queue, cap, name, blob, replace) == Admitted::Closed {
                DAYLINE_SAVE_FAILED.store(true, Relaxed);
            }''')
        after = '            forget(pending, name, blob);\n            if let Err(payload) = written {'
        code = once(code, after,
                    '''            if written.is_err() {
                DAYLINE_SAVE_FAILED.store(true, Relaxed);
            }
''' + after)
    else:
        dropped = 'COUNTS.no_room.load(Relaxed)'
        code = once(code, '    if !sent {\n        forget(name, &blob);',
                    '''    if !sent {
        DAYLINE_SAVE_FAILED.store(true, Relaxed);
        forget(name, &blob);''')

    if 'fn dayline_cache_incomplete()' not in code:
        code += '''
// A replay is a separate process. Keep the short deadline for a game exit.
static DAYLINE_SAVE_FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn dayline_writer_limit() -> Duration {
    if super::make::DAYLINE_OFFLINE.load(Relaxed) {
        Duration::from_secs(120)
    } else {
        Duration::from_secs(2)
    }
}

/// Sample after end() and save_created(). Some drivers do not return
/// cacheable blobs, so this is advisory even after successful creation.
pub(super) fn dayline_cache_incomplete() -> bool {
    COUNTS.queue.load(Relaxed) != 0
        || DAYLINE_SAVE_FAILED.load(Relaxed)
        || COUNTS.write_failed.load(Relaxed) != 0
        || COUNTS.blob_failed.load(Relaxed) != 0
        || entries_dir().is_none()
        || DROPPED != 0
}
'''.replace('DROPPED', dropped)
    blobs.write_text(code, encoding='utf-8')
    make.write_text(replay, encoding='utf-8')
