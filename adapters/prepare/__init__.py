"""Offline game shader preparation for the pinned Dayline engines."""
from pathlib import Path

HERE = Path(__file__).resolve().parent


def replace_once(source, before, after):
    if source.count(before) != 1:
        raise ValueError(f'Unexpected upstream preparation code at {before!r}')
    return source.replace(before, after, 1)


def apply(name, tree):
    if name in ('vodka', 'kovak'):
        # Native commands do streaming discovery and use their own device,
        # translation cache and driver guards. Fail closed on contract drift.
        app = tree / ('runtime/src' if name == 'kovak' else 'apps/larp/src')
        cli = (app / ('cli.rs' if name == 'kovak' else 'main.rs')).read_text(encoding='utf-8')
        body = (app / 'translate/prepare.rs').read_text(encoding='utf-8')
        if 'PrepareShaders {' not in cli or 'prepare_mode:' not in cli or not all(
                token in body for token in ('Full', 'pipeline_host', 'use_shader_cache', 'warm_container',
                                             'check_pipeline(', 'files scanned:', 'PROGRESS ', 'prepared     ')):
            raise ValueError(f'Unexpected {name} prepare-shaders contract')
        if name == 'kovak':
            kovak_settings(tree, app, body)
        return
    if name != 'larp':
        raise ValueError(f'Unknown engine {name}')

    app = tree / 'apps/larp/src'
    gpu = tree / 'crates/larp-gpu/src'
    main = app / 'main.rs'
    lib = gpu / 'lib.rs'
    cache = tree / 'crates/larp-pipeline/src/cache.rs'
    make = gpu / 'pipeline/make.rs'
    pipeline = gpu / 'pipeline.rs'

    cli = replace_once(main.read_text(encoding='utf-8'), 'mod translate;', 'mod dayline_prepare;\nmod translate;')
    # rc.3 already has a shader-only command. Keep its dry runs and title
    # validation intact, dispatching only Dayline's explicit full mode here.
    cli = replace_once(cli, '    PrepareShaders {', '''    PrepareShaders {
        /// Prepare disk shaders and check driver pipelines without running the title.
        #[arg(long, value_parser = ["full"], conflicts_with_all = ["dry_run", "title", "console"])]
        prepare_mode: Option<String>,''')
    cli = replace_once(cli, '#[arg(long, required_unless_present = "dry_run")]',
                       '#[arg(long, required_unless_present_any = ["dry_run", "prepare_mode"])]')
    dispatch = '        Command::PrepareShaders { paths, title, console, .. } => {'
    cli = replace_once(cli, dispatch, '''        Command::PrepareShaders { paths, prepare_mode: Some(_), .. } => {
            let [path] = paths.as_slice() else {
                anyhow::bail!("full mode expects one game directory");
            };
            dayline_prepare::run(path.clone())
        }
''' + dispatch)
    library = replace_once(lib.read_text(encoding='utf-8'), 'pub mod shader_cache;',
                           'pub mod shader_cache;\npub mod dayline_prepare;')

    # The shader cache hashes its own source. Keep it byte-identical. Use
    # the normal cache writer synchronously only in the offline process, so
    # progress counts published entries and disk failures reach the launcher.
    store = replace_once(cache.read_text(encoding='utf-8'), 'impl Cache {', '''
static DAYLINE_WRITE_FAILED: OnceLock<AtomicBool> = OnceLock::new();

impl Cache {
    pub fn dayline_offline_writes() -> &'static AtomicBool {
        DAYLINE_WRITE_FAILED.get_or_init(|| AtomicBool::new(false))
    }
''')
    # Reuse rc.3's durable path, including validation and generation tracking.
    store = replace_once(store, 'self.get_or_insert_framed(key, decode, convert, self.inner.persist)',
                         'self.get_or_insert_framed(key, decode, convert, self.inner.persist || DAYLINE_WRITE_FAILED.get().is_some())')
    for operation in ('validate_persisted_path(&path)', 'write_entry(&path, &output, true, true)'):
        store = replace_once(store, operation + '?;', operation + '''.inspect_err(|_| {
                if let Some(failed) = DAYLINE_WRITE_FAILED.get() {
                    failed.store(true, Ordering::Relaxed);
                }
            })?;''')
    for path, body in [(main, cli), (lib, library), (cache, store)]:
        path.write_text(body, encoding='utf-8')
    # Expose the existing hardware worker limits and AMD safety exclusion.
    with make.open('a', encoding='utf-8') as f:
        f.write('''
pub(crate) fn dayline_workers() -> usize {
    worker_count().0.clamp(1, if amd_host() { 8 } else { 16 })
}

pub(crate) fn dayline_skip(hash: &str) -> bool {
    leave_out().iter().any(|h| h == hash)
        || (hash == AMD_GLASS_PREPASS && glass_skipped(
            larp_core::switch::asked("LARP_AMD_GLASS_PREPASS"),
            || !crate::host::on_wine() && amd_host(),
        ))
}
''')
    with pipeline.open('a', encoding='utf-8') as f:
        f.write('\npub(crate) use make::{dayline_workers, dayline_skip};\n')
    for target, src in [(app, 'scan.rs'), (gpu, 'device.rs')]:
        (target / 'dayline_prepare.rs').write_bytes((HERE / src).read_bytes())

    # Share the pinned VODKA streaming reader (same build input as the
    # existing renderer). Keep LARP's own decoder and record-name handling.
    vodka = HERE.parents[1] / 'build/vodka-source'
    read = (vodka / 'apps/larp/src/translate/discovery.rs').read_text(encoding='utf-8')
    read = replace_once(read, 'sgd5::unpacked(data)',
                        'sgd5::records(data).filter_map(|record| record.unpack())')
    (app / 'dayline_prepare').mkdir(exist_ok=True)
    (app / 'dayline_prepare/discovery.rs').write_text(read, encoding='utf-8')
    sgd = Path('crates/larp-game/src/sgd5.rs')
    records = (vodka / sgd).read_text(encoding='utf-8')
    with (tree / sgd).open('a', encoding='utf-8') as f:
        f.write('\n' + records[records.index('pub fn record_headers('):records.index('fn record(file:')])


def kovak_settings(tree, app, body):
    # This tag's native command omits four screen effects from the gameplay
    # cache key when the player changed them. Reuse the exact parser without
    # calling settings::load (which creates a file on first launch).
    settings = tree / 'engine/services/src/settings.rs'
    code = settings.read_text(encoding='utf-8')
    start = code.index('    let file = file::File::parse(&text);', code.index('pub fn load(path: PathBuf)'))
    end = code.index('    for o in &mut opts {', start)
    with settings.open('a', encoding='utf-8') as f:
        f.write('''
pub fn prepare_screen_effects(path: &Path) -> std::io::Result<()> {
    let text = read_settings(path)?.unwrap_or_default();
''' + code[start:end] + '''
    for o in &mut opts {
        if matches!(o.def.target, Target::ScreenEffect(_)) {
            o.running = o.wanted;
            ours(o.def.target, o.written());
        }
    }
    Ok(())
}
''')
    cfg = '    let cfg = kovak_core::Config::load()?;'
    body = replace_once(body, cfg, cfg + '''
    let root = match paths.as_slice() {
        [path] if path.is_dir() => Some(path),
        _ => cfg.game_dir.as_ref(),
    };
    let manifest = root.and_then(|dir| std::fs::read_to_string(dir.join("MicrosoftGame.config")).ok())
        .unwrap_or_default();
    let title = kovak_hle::runtime::Title::from_manifest(&manifest);
    kovak_hle::settings::prepare_screen_effects(
        &cfg.data_dir.join(format!("{:08X}/settings.ini", title.id)))?;''')
    (app / 'translate/prepare.rs').write_text(body, encoding='utf-8')
