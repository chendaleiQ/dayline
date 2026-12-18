            Band::Selected => {
                // LarpCity's recommendations may have one, two or three actions.
                for button in spans {
                    let x = edge(button.column);
                    let end = (x + body.width(&button.text) + px(8)).min(right);
                    let (bg, fg) = if button.tone == Tone::Heading {
                        (p.accent, p.accent_fg)
                    } else {
                        (p.surface_hover, p.fg_muted)
                    };
                    pic.rect([x, t, end, b], px(6), bg);
                    body.draw(&mut pic, button.text.trim_matches(['[', ']']), [x, end, mid], Center, fg);
                }
            }
