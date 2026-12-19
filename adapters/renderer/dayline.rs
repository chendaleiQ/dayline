//! Dayline paints the rows. VODKA owns presentation, HDR conversion,
//! frame-generation submission, uploads, pooling and resize invalidation.
use super::{Look, Panel, menu_look, paint, size, palette, PanelPosition};
use super::copy::Output;
use super::places::Place;
use super::fit::{Fit, Room};
use larp_overlay::Picture;

pub(super) fn draw(place: Place, panel: &Panel, output: Output, room: Room) -> Option<(Picture, Fit)> {
    let (width, height) = output.size;
    if width == 0 || height == 0 { return None; }
    let unit = height as f32 / 1080.0;
    let pad = (16.0 * unit).round().max(1.0) as u32;
    let mut look = match place {
        Place::Middle => menu_look(panel, width, height)?,
        Place::Corner => Look::corner((unit * output.percent as f32 / 100.0).max(0.625)),
        _ => Look::corner(unit.max(0.625)),
    };
    let (w, h) = size(panel, &look);
    let (mut left, mut right, mut y) = (pad, width.checked_sub(pad)?, pad);
    if matches!(place, Place::Top | Place::Alert) {
        y = y.max(room.top_bottom.saturating_add(pad / 2));
        if y < room.corner_bottom {
            let start = room.corner_right.saturating_add(pad);
            let end = room.corner_left.unwrap_or(width).saturating_sub(pad);
            if end.saturating_sub(start) >= look.px(w) {
                (left, right) = (start, end);
            } else {
                y = room.corner_bottom.saturating_add(pad / 2);
            }
        }
    }
    if place != Place::Middle {
        look.scale = look.scale.min(right.checked_sub(left)? as f32 / w as f32)
            .min(height.checked_sub(y + pad)? as f32 / h as f32);
    }
    if look.scale < 0.25 { return None; }
    let pic = paint::raster(panel, look);
    let max_x = width.checked_sub(pic.width)?;
    let max_y = height.checked_sub(pic.height)?;
    let (x, y) = match place {
        Place::Middle => (max_x / 2, max_y / 2),
        Place::Corner => {
            use PanelPosition::*;
            let x = if matches!(output.position, TopRight | BottomRight) { max_x.checked_sub(pad)? } else { pad };
            let y = if matches!(output.position, BottomLeft | BottomRight) { max_y.checked_sub(pad)? } else { pad };
            (x, y)
        }
        _ => ((max_x / 2).clamp(left, right.checked_sub(pic.width)?.max(left)), y),
    };
    // The compositor takes premultiplied RGBA. Keep text and controls solid.
    let mut pixels = pic.pixels;
    let mut alpha = vec![255; pixels.len()];
    let opacity = (output.opacity.min(100) * 255 + 50) / 100;
    let bg = palette().bg;
    for (rgb, a) in pixels.iter_mut().zip(&mut alpha) {
        if *rgb == bg {
            *a = opacity as u8;
            *rgb = rgb.map(|c| ((u32::from(c) * opacity + 127) / 255) as u8);
        }
    }
    let picture = Picture { width: pic.width, height: pic.height, pixels, alpha, corner: 0 };
    Some((picture, Fit { x, y, scale: look.scale, most: w as f32 }))
}
