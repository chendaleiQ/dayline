//! VODKA panel styles for LarpCity's native presenters.
mod font;
mod paint;

use super::{Band, Panel, Picture, Place, Tone};
use std::sync::{Arc, OnceLock};

fn text_columns(text: &str) -> u16 {
    larp_core::i18n::display_width(text).min(usize::from(u16::MAX)) as u16
}

fn fit(panel: &Panel, width: u32, height: u32, text: f32) -> Option<Look> {
    let mut look = menu_look(panel, width, height).unwrap_or_else(|| Look::menu(1.0));
    let (w, h) = size(panel, &look);
    look.scale = (look.scale * text).min(width as f32 / w as f32).min(height as f32 / h as f32);
    (look.scale >= 0.25).then_some(look)
}

pub(super) fn draw(place: Place, panel: &Panel, width: u32, height: u32, corner: f32, inset: u32) -> Option<(Picture, u32)> {
    let (look, offset) = match place {
        Place::Middle => (fit(panel, width, height, 1.0)?, 0),
        Place::Top | Place::Corner | Place::Note | Place::Hint => {
            let mut look = Look::corner(corner);
            let (w, h) = size(panel, &look);
            look.scale = corner.min(width as f32 / (w + 2 * inset) as f32)
                .min(height as f32 / (h + 2 * inset) as f32);
            if look.scale < 0.25 { return None; }
            (look, look.px(inset))
        }
        Place::Pointer => return None,
    };
    Some((paint::raster(panel, look), offset))
}

/// Show the extended F10 menu with LarpCity's live size and opacity preferences.
/// Apply translucency to the page background alone so controls stay legible.
pub fn show(panel: Panel, text: f32, see: u8) {
    super::show_painted(Arc::new(move |width, height| {
        let look = fit(&panel, width, height, text)?;
        let pic = paint::raster(&panel, look);
        let page = palette().page();
        let opacity = (255.0 * (1.0 - f32::from(see) / 100.0)).round() as u8;
        let rgba = pic.pixels.into_iter().map(|rgb| {
            let [r, g, b] = rgb;
            [r, g, b, if rgb == page { opacity } else { 255 }]
        }).collect();
        Some((pic.width, pic.height, rgba))
    }));
}
