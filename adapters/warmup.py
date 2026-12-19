"""Match the live cache identity, with optional read-only local PSO recipes."""
from pathlib import Path

from .renderer.apply import once


def apply(name, tree):
    if name not in ('larp', 'vodka', 'kovak'):
        raise ValueError(name)
    pipeline = tree / ('engine/renderer/src' if name == 'kovak' else 'crates/larp-gpu/src') / 'pipeline'
    manifest = pipeline / 'manifest.rs'
    source = once(manifest.read_text(), 'env: blob_env(std::env::vars_os()),',
                  'env: blob_env(dayline_manifest_env()),')
    if 'fn dayline_manifest_env()' not in source:
        source += Path(__file__).with_name('manifest.rs').read_text().replace(
            'CORE_', 'KOVAK_' if name == 'kovak' else 'LARP_')
    manifest.write_text(source)
    created = pipeline / 'created.rs'
    source = created.read_text()
    for tag in ('b"VICPSOS1"', 'b"VICPSHD1"', '"created-pipelines.bin"', '"created-shaders.bin"'):
        if tag not in source:
            raise ValueError(f'{name}: unrecognised pipeline history, missing {tag}')
    # Read the two raw catalogs and optional quad-mask variant keys together.
    # All writes, usage statistics and driver blobs remain target-local.
    start = source.index("pub(crate) fn quads()")
    end = source.index("\n}", start)
    quads = once(source[start:end], "super::blobs::dir()", "super::make::dayline_history()")
    created.write_text(source[:start] + quads + source[end:])
    source = created.read_text()
    if name == 'larp':
        make = pipeline / 'make.rs'
        body = once(make.read_text(), 'super::blobs::dir().map(|dir| super::created::read_listed(',
                    'dayline_history().map(|dir| super::created::read_listed(')
        body = once(body, '                super::created::seed(read);', '''                if DAYLINE_SEED.get().is_none() {
                    super::created::seed(read);
                }''')
        make.write_text(body)
    else:
        for kind in ('HashMap', 'Vec'):
            old = 'let Some(dir) = super::blobs::dir() else { return ' + kind + '::new() };'
            source = once(source, old, old.replace('blobs::dir', 'make::dayline_history'))
        created.write_text(source)
