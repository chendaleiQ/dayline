    // All eleven LarpCity catalogues, including Traditional Chinese and Cyrillic,
    // plus paths and key names outside the embedded Simplified Chinese atlas.
    // Allocate only touched 128-codepoint pages for each font size.
    #[cfg(windows)]
    if !ch.is_ascii() && !matches!(face, Face::Logo) && chinese_index(ch).is_none() {
        type Page = Box<[OnceLock<Option<Glyph>>]>;
        static EXTRA: [OnceLock<Box<[OnceLock<Page>]>>; MAX_SIZE + 1] =
            [const { OnceLock::new() }; MAX_SIZE + 1];
        let code = ch as usize;
        let pages = EXTRA[size].get_or_init(|| {
            (0..0x110000 / 128).map(|_| OnceLock::new()).collect()
        });
        let page = pages[code / 128].get_or_init(|| (0..128).map(|_| OnceLock::new()).collect());
        if let Some(g) = page[code % 128].get_or_init(|| {
            native_font::render(ch, size).or_else(|| {
                let width = size as u32;
                let mask = super::super::font::rasterize_unicode(
                    ch, width, width, larp_core::i18n::language() == "zh-TW",
                )?;
                Some(Glyph { width: size, advance: size as f32, mask, left: 0, top: -(size as i32 / 2) })
            })
        }) {
            return g;
        }
    }
