    // The baked alphabet covers only the original menu. Allocate pages of
    // DirectWrite glyphs lazily as the launcher supplies new labels.
    #[cfg(windows)]
    if !ch.is_ascii() && !matches!(face, Face::Logo) && chinese_index(ch).is_none() {
        type Page = Box<[OnceLock<Option<Glyph>>]>;
        static EXTRA: [OnceLock<Box<[OnceLock<Page>]>>; MAX_SIZE + 1] =
            [const { OnceLock::new() }; MAX_SIZE + 1];
        let code = ch as usize;
        let pages = EXTRA[size].get_or_init(|| (0..0x110000 / 128).map(|_| OnceLock::new()).collect());
        let page = pages[code / 128].get_or_init(|| (0..128).map(|_| OnceLock::new()).collect());
        if let Some(g) = page[code % 128].get_or_init(|| native_font::render(ch, size)) { return g; }
    }
