// Draw directly in the F10 software painter. Never translate the binding
// token on disk or in the change journal. Multiple bindings stay visible.
fn mouse_key(key: &str) -> Option<(usize, &'static str)> {
    match key.trim() {
        "Mouse1" | "0x01" => Some((1, "左键")),
        "Mouse2" | "0x02" => Some((2, "右键")),
        "Mouse3" | "0x04" => Some((3, "中键")),
        "Mouse4" | "0x05" => Some((4, "侧键 4")),
        "Mouse5" | "0x06" => Some((5, "侧键 5")),
        _ => None,
    }
}

fn binding_value(pic: &mut Picture, look: Look, text: &str, [left, right, mid]: [u32; 3], fg: Rgb, bg: Rgb) {
    let px = |n| look.px(n);
    let font = Font(Body, px(16));
    let mut x = left;
    let accent = palette().accent;
    for (i, token) in text.split(',').enumerate() {
        if i > 0 {
            if x + px(32) >= right {
                break;
            }
            font.draw(pic, "/", [x, right, mid], Left, fg);
            x += px(14);
        }
        let label = if let Some((key, label)) = mouse_key(token) {
            if x + px(26) >= right {
                break;
            }
            let top = mid.saturating_sub(px(12));
            let mut rect = |l, t, r, b, radius, ink| {
                pic.rect([x + px(l), top + px(t), x + px(r), top + px(b)], px(radius), ink);
            };
            rect(4, 0, 21, 24, 8, fg);
            rect(5, 1, 20, 23, 7, bg);
            for (button, l, t, r, b) in [
                (1, 6, 3, 12, 11), (2, 13, 3, 19, 11), (3, 11, 4, 14, 10),
                (4, 0, 13, 3, 18), (5, 0, 6, 3, 11),
            ] {
                if button == 3 { rect(10, 3, 15, 11, 2, bg); }
                rect(l, t, r, b, 2, if button == key { accent } else { blend(bg, fg, 0.35) });
            }
            x += px(27);
            label
        } else {
            token.trim()
        };
        if x >= right { break; }
        font.draw(pic, label, [x, right, mid], Left, fg);
        x += font.width(label) + px(8);
    }
}
