// A cache hit can either load a blob or skip work because it already exists.
// PASSED_OVER includes manifest skips. Never add those a second time.
pub(crate) fn pipeline_cache_rows(panel: &mut Panel, (loaded, skipped, new): (u64, u64, u64)) {
    use crate::overlay::{Row, Span};
    let reused = loaded.saturating_add(skipped);
    for text in [
        format!("复用 {reused}  新建 {new}"),
        format!("复用明细  加载 {loaded}  跳过 {skipped}"),
    ] {
        panel.columns = panel.columns.max(text_columns(&text));
        panel.rows.push(Row {
            band: Band::Plain,
            spans: vec![Span { column: 0, text, tone: Tone::Text }],
        });
    }
}

// Keep the core's native queue and fill value, including LARP's shader weighting.
pub(crate) fn pipeline_banner(
    made: u64,
    of: u64,
    filled: u16,
    cache: (u64, u64, u64),
) -> Panel {
    use super::{Row, Span};
    let headline = if of == 0 {
        "正在检查着色器缓存…"
    } else if made == of {
        "即将完成启动…"
    } else {
        "正在准备渲染管线…"
    };
    let mut panel = Panel {
        columns: 40,
        rows: vec![Row {
            band: Band::Plain,
            spans: vec![Span { column: 0, text: headline.into(), tone: Tone::Text }],
        }],
    };
    if of != 0 {
        let count = if of < 10_000_000_000_000 {
            format!("{made} / {of}")
        } else {
            format!("{:.5e} / {:.5e}", made as f64, of as f64)
        };
        panel.rows.push(Row {
            band: Band::Progress,
            spans: vec![
                Span { column: 0, text: "队列进度".into(), tone: Tone::Text },
                Span { column: panel.columns.saturating_sub(count.len() as u16), text: count, tone: Tone::Value },
            ],
        });
        panel.rows.push(Row {
            band: Band::Meter { parts: vec![(filled, palette().accent)], mark: None, thick: 7 },
            spans: Vec::new(),
        });
        pipeline_cache_rows(&mut panel, cache);
    }
    panel
}
