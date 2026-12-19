"""Let a separate, offline invocation drain the engine's real PSO history.

The listing, deduplication, compiler guards, cache identity and writer all
remain the engine's. A game run still submits its list asynchronously. Offline
we submit on the command thread first so "zero waiting" cannot race the reader.
"""
from pathlib import Path

from .renderer.apply import once


def apply(name, tree):
    larp, vodka, kovak = (name == n for n in ('larp', 'vodka', 'kovak'))
    if not (larp or vodka or kovak):
        raise ValueError(name)
    gpu = tree / ('engine/renderer/src' if kovak else 'crates/larp-gpu/src')
    app = tree / ('runtime/src' if kovak else 'apps/larp/src')
    main = app / ('application/mod.rs' if kovak else 'main.rs')
    cli = app / 'cli.rs' if kovak else main
    enum = 'enum Command {\n'
    variant = 'DaylinePipelines'
    pattern = variant
    if vodka:
        # Match the console used by VODKA's native prepare-shaders and run.
        variant += ''' {
        #[arg(long, value_enum, default_value_t = Console::SeriesX)]
        console: Console,
    }'''
        pattern += ' { console }'
    cli.write_text(once(cli.read_text(), enum, enum + '''    #[command(hide = true, name = "dayline-pipelines")]
    ''' + variant + ',\n'))
    setup = '''
            let cfg = larp_core::Config::load()?;
            let shaders = cfg.cache_subdir("shaders")?;
            larp_hle::modules::d3d12x::use_shader_cache(shaders);
            larp_hle::modules::d3d12x::shader_replace::open().map_err(anyhow::Error::msg)?;
'''
    if kovak:
        setup = setup.replace('larp_', 'kovak_')
        setup += '''            kovak_hle::settings::prepare_screen_effects(&cfg.data_dir.join("7952987A/settings.ini"))?;
'''
    if vodka:
        setup = '''
            if matches!(console, Console::SeriesS) {
                larp_gpu::console::set(larp_gpu::console::Console::SeriesS);
            }''' + setup
        setup += '''            larp_hle::settings::prepare_screen_effects(&cfg.data_dir.join("7952987A/settings.ini"));
'''
    if larp:
        run = app / 'run.rs'
        text = run.read_text()
        for func in ('pipelines_dir', 'preload_threads_setting'):
            text = once(text, f'\nfn {func}(', f'\npub(crate) fn {func}(')
        # Use the same menu-to-environment mapping without creating a game
        # storage directory in offline mode.
        marker = '    let value = larp_hle::settings::menu_reader(&settings);'
        text = once(text, marker, """    dayline_choices(&settings, stream, card)
}

pub(crate) fn dayline_choices(settings: &std::path::Path, stream: Option<u64>, card: Option<u64>) -> (Option<u64>, Option<u64>) {
""" + marker)
        run.write_text(text)
        setup = '''
            let cfg = larp_core::Config::load()?;
            let settings = title_settings_file(&cfg).unwrap_or_else(|| cfg.data_dir.join("7952987A/settings.ini"));
            let _ = run::dayline_choices(&settings, None, None);
            let threads = larp_hle::settings::layer_value(&settings, "preload_threads");
            larp_hle::modules::d3d12x::configure_preload_threads(run::preload_threads_setting(threads.as_deref()));
            larp_hle::modules::d3d12x::use_shader_cache(
                cfg.cache_subdir("shaders")?, run::pipelines_dir(&cfg, &settings)?);
            open_shader_replacements()?;
'''
    call = 'kovak_gpu' if kovak else 'larp_gpu'
    switch = '    match command {\n' if kovak else '    match cli.command {\n'
    main.write_text(once(main.read_text(), switch, switch + f'        Command::{pattern} => {{' + setup +
                         f'''            {call}::pipeline::dayline_pipelines().map_err(anyhow::Error::msg)
        }}
'''))
    make = gpu / 'pipeline/make.rs'
    text = make.read_text()
    index = text.index('\nfn listed(')
    end = text.index('\n}', index)
    body = text[index:end]
    worker = 'kovak' if kovak else 'larp'
    start = f'let spawned = std::thread::Builder::new().name("{worker}-pipelines-listed".into()).spawn('
    body = once(body, start + ('move ' if vodka else '') + '|| {', 'let submit = move || {')
    tail = '    });\n    if let Err(e) = spawned {'
    body = once(body, tail, '''    };
    if DAYLINE_OFFLINE.load(Ordering::Relaxed) {
        submit();
        return;
    }
    ''' + start + '''submit);
    if let Err(e) = spawned {''')
    marker = '        tracing::info!(\n            ' + ('catalog_bytes,' if larp else 'listed = ')
    body = once(body, marker, '''        if DAYLINE_OFFLINE.load(Ordering::Relaxed) {
            DAYLINE_SUBMITTED.store(queued + variants, Ordering::Relaxed);
            DAYLINE_UNAVAILABLE.store(without_shader, Ordering::Relaxed);
        }
''' + marker)
    invoke = 'listed(false, false, predictions(), ProgressCounts::sample());' if vodka else 'listed();'
    source = (Path(__file__).with_name('replay.rs').read_text()
              .replace('/* submit */', invoke)
              .replace('/* shader writes */', 'let failed = larp_pipeline::Cache::dayline_offline_writes();' if larp else '')
              .replace('/* check writes */', 'if failed.load(Ordering::Relaxed) { println!("DAYLINE_CACHE_WARN"); }' if larp else ''))
    make.write_text(text[:index] + body + text[end:] + '\n' + source)
    pipeline = gpu / 'pipeline.rs'
    pipeline.write_text(pipeline.read_text() + '\npub use make::dayline_pipelines;\n')
