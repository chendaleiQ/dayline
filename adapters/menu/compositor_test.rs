// Stand-ins for the compositor's plain data types. The real Dayline rasterizer,
// fit logic and conversion to premultiplied RGBA are compiled by test_menu.py.
#[derive(Clone, Copy, PartialEq)]
enum PanelPosition { TopLeft, TopRight, BottomLeft, BottomRight }
mod places {
    #[derive(Clone, Copy, PartialEq)]
    pub(super) enum Place { Middle, Corner, Top, Alert }
}
mod copy {
    #[derive(Clone, Copy)]
    pub(super) struct Output {
        pub size: (u32, u32),
        pub position: super::PanelPosition,
        pub opacity: u32,
        pub percent: u32,
    }
}
mod fit {
    #[derive(Default, Clone, Copy)]
    pub(super) struct Room {
        pub corner_right: u32,
        pub corner_left: Option<u32>,
        pub corner_bottom: u32,
        pub top_bottom: u32,
    }
    pub(super) struct Fit { pub x: u32, pub y: u32, pub scale: f32, pub most: f32 }
}
mod dayline;

#[test]
fn compositor_keeps_cards_inside_the_frame() {
    use places::Place::*;
    let panel = Panel { columns: 30, rows: vec![Row {
        band: Band::Plain,
        spans: vec![Span { column: 0, text: "DAYLINE".into(), tone: Tone::Text }],
    }; 5] };
    for size in [(640, 360), (1280, 720), (1920, 1080), (3440, 1440)] {
        use PanelPosition::*;
        for position in [TopLeft, TopRight, BottomLeft, BottomRight] {
            let output = copy::Output { size, position, opacity: 80, percent: 100 };
            let mut room = fit::Room::default();
            for place in [Corner, Top, Alert, Middle] {
                let (pic, fit) = dayline::draw(place, &panel, output, room).unwrap();
                assert!(fit.x + pic.width <= size.0 && fit.y + pic.height <= size.1);
                assert_eq!(pic.alpha.len(), pic.pixels.len());
                assert!(pic.alpha.contains(&204) && pic.alpha.contains(&255));
                assert!(pic.pixels.iter().zip(&pic.alpha).all(|(rgb, a)| rgb.iter().all(|c| c <= a)));
                match place {
                    Corner if position == TopLeft || position == TopRight => {
                        if position == TopLeft { room.corner_right = fit.x + pic.width; }
                        else { room.corner_left = Some(fit.x); }
                        room.corner_bottom = fit.y + pic.height;
                    }
                    Top | Alert => {
                        assert!(fit.y >= room.corner_bottom || (fit.x >= room.corner_right
                            && fit.x + pic.width <= room.corner_left.unwrap_or(size.0)));
                        assert!(fit.y >= room.top_bottom);
                        room.top_bottom = fit.y + pic.height;
                    }
                    Middle => assert_eq!(fit.x, (size.0 - pic.width) / 2),
                    _ => {}
                }
            }
        }
    }
    for size in [(0, 0), (1, 1)] {
        let output = copy::Output { size, position: PanelPosition::TopLeft, opacity: 100, percent: 100 };
        assert!(dayline::draw(Top, &panel, output, fit::Room::default()).is_none());
    }
}
