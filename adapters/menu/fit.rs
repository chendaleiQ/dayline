    }).or_else(|| {
        // The output can be smaller than the usual 720p target. Keep F10
        // visible and dismissible even when the game runs in a small window.
        if !panel.rows.iter().any(|row| matches!(row.band, Band::Hints)) { return None; }
        let mut compact = Look { setting: 30, ..look };
        let (w, h) = size(panel, &compact);
        compact.scale = (width as f32 / w as f32).min(height as f32 / h as f32);
        (compact.scale >= 0.25).then_some(compact)
    })
