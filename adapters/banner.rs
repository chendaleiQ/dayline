// Match VODKA's Chinese pipeline banner. The queue and the weighting of
// shader work remain the responsibility of the core reporting progress.
pub(crate) fn pipeline_banner(
    made: u64,
    of: u64,
    filled: u16,
    cache: Option<(u64, u64, u64)>,
) -> Panel {
    use super::{Row, Span};
    let headline = if of == 0 {
        "正在检查着色器缓存…"
    } else if made == of {
        "即将完成启动…"
    } else {
        "正在编译渲染管线…"
    };
    let plain = |text| Row {
        band: Band::Plain,
        spans: vec![Span { column: 0, text, tone: Tone::Text }],
    };
    let mut panel = Panel { columns: 40, rows: vec![plain(headline.into())] };
    let detail = cache.map(|(loaded, skipped, new)| {
        format!("已加载 {loaded}  已跳过 {skipped}  新建 {new}")
    });
    if let Some(line) = &detail {
        panel.columns = panel.columns.max(text_columns(line));
    }
    if of != 0 {
        let count = if of < 10_000_000_000_000 {
            format!("{made} / {of}")
        } else {
            format!("{:.5e} / {:.5e}", made as f64, of as f64)
        };
        panel.rows.push(Row {
            band: Band::Progress,
            spans: vec![
                Span { column: 0, text: "渲染管线".into(), tone: Tone::Text },
                Span { column: panel.columns.saturating_sub(count.len() as u16), text: count, tone: Tone::Value },
            ],
        });
        panel.rows.push(Row {
            band: Band::Meter { parts: vec![(filled, palette().accent)], mark: None, thick: 7 },
            spans: Vec::new(),
        });
    }
    if let Some(line) = detail {
        panel.rows.push(plain(line));
    }
    panel
}
