//! Translate the core's latest measurements at the UI boundary. Frame timing,
//! budget estimates and the alert state machine stay with the upstream core.
use super::{Band, Panel, Row, Span, Tone, text_columns};
use larp_overlay::{Limiter, Notice, PerfView, perf::FrameWarp};

fn span(column: u16, text: impl Into<String>, tone: Tone) -> Span {
    Span { column, text: text.into(), tone }
}

pub(super) fn notice(notice: Notice) -> Panel {
    let mut lines = Vec::new();
    match notice {
        Notice::Warning { headline, detail, keys } => {
            lines.push((headline, Tone::Fixed));
            lines.push((detail, Tone::Text));
            lines.extend(keys.into_iter().map(|hint| (hint.action, Tone::Dim)));
        }
        Notice::Limiter(limit) => {
            lines.push((limit.headline, Tone::Heading));
            if let Some(tip) = limit.tip { lines.push((tip, Tone::Text)); }
        }
        Notice::Progress { headline, .. } => lines.push((headline, Tone::Text)),
    }
    let columns = lines.iter().map(|(s, _)| text_columns(s)).max().unwrap_or(0).max(34);
    let rows = lines.into_iter().map(|(text, tone)| Row {
        band: Band::Plain, spans: vec![span(0, text, tone)],
    }).collect();
    Panel { columns, rows }
}

pub(super) use rows::performance;
mod rows {
    use super::*;
    use crate::hostmem::{Place, Pool};
    use super::super::simplified_chinese as zh;
    const COLUMNS: u16 = 30;

    include!("hud_rows.rs");

    fn limiter(rows: &mut Vec<Row>, d: Option<Limiter>) {
        let Some(d) = d else { return };
        rows.push(line("Limiter", d.headline, if d.urgent { Tone::Fixed } else { Tone::Value }));
        if let Some(tip) = d.tip {
            rows.push(Row { band: Band::Plain, spans: vec![right(tip, Tone::Dim)] });
        }
    }

    pub(crate) fn performance(view: PerfView) -> Panel {
        let mut head = vec![];
        if let (Some(fps), Some(ms)) = (view.fps, view.frame_ms) {
            let mut number = format!("{fps:.0}");
            if let Some(fg) = view.frame_generation { number.push_str(&format!(" ({:.0})", fg.fps)); }
            let after = text_columns(&number) + 1;
            head.push(span(0, number, Tone::Heading));
            head.push(span(after, "fps", Tone::Dim));
            head.push(right(format!("{ms:.1} ms"), Tone::Value));
        } else {
            head.push(span(0, "- fps", Tone::Dim));
        }
        let mut rows = vec![Row { band: Band::Head, spans: head }];
        if let Some(([rw, rh], [ow, oh])) = view.render {
            rows.extend(resolution_rows([rw, rh, ow, oh]));
        }
        if view.full.is_some() {
            let mut sorted = view.frames_ms.clone();
            sorted.sort_by(f32::total_cmp);
            let median = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
            let top = sorted.last().copied().unwrap_or(0.0).max(1000.0 / 30.0);
            let bars = view.frames_ms.iter().map(|&ms| {
                let tone = if ms > 1.5 * median { Tone::Fixed } else { Tone::Value };
                ((ms / top * 255.0).clamp(0.0, 255.0) as u8, tone)
            }).collect();
            rows.push(Row { band: Band::Bars(bars), spans: vec![] });
        }
        let sample = |label, ms: Option<f32>, tone| match ms {
            Some(ms) => line(label, rate_and_time(ms), tone),
            None => line(label, "-", Tone::Dim),
        };
        rows.push(sample("1% low", view.lows.map(|l| l.one_percent_ms), Tone::Value));
        if view.full.is_some() {
            rows.push(sample("0.1% low", view.lows.map(|l| l.tenth_percent_ms), Tone::Value));
            rows.push(sample("longest", view.lows.map(|l| l.longest_ms), Tone::Dim));
        }
        limiter(&mut rows, view.limiter);
        let Some(full) = view.full else { return Panel { columns: COLUMNS, rows } };
        if let Some(busy) = full.gpu_percent {
            let copied = full.copied_mb.map_or_else(String::new, |v| format!("  {v:.0} MB/帧"));
            rows.push(line("GPU", format!("{busy:.0}%{copied}"), Tone::Value));
        }
        if let Some(cpu) = full.cpu {
            let load = |v| if v >= 90.0 { Tone::Fixed } else { Tone::Value };
            rows.push(line("CPU", format!("{:.0}%  整机 {:.0}%", cpu.own, cpu.pc), load(cpu.pc)));
            if let Some(busiest) = cpu.busiest_thread {
                rows.push(line("busiest thread", format!("{busiest:.0}%"), load(busiest)));
            }
        }
        rows.push(line("RAM", format!("{:.1} GB", gb(full.ram)), Tone::Value));
        if let Some(vram) = full.vram {
            rows.extend(vram_rows(vram.used, vram.target, vram.budget));
            memory(&mut rows, vram.budget, vram.used);
        }
        if let Some((used, budget)) = full.shared {
            let tone = if used > budget { Tone::Fixed } else { Tone::Value };
            rows.push(line("shared", format!("{:.1} / {:.1} GB", gb(used), gb(budget)), tone));
        }
        match full.frame_warp {
            Some(FrameWarp::Active { input_age_ms, gpu_ms, degrees }) => {
                rows.push(line("frame warp", "Reflex 2", Tone::Value));
                rows.push(line("input age", format!("{input_age_ms:.1} ms"), Tone::Value));
                rows.push(line("warp gpu", format!("{gpu_ms:.2} ms  {degrees:.1} 度"), Tone::Value));
            }
            Some(FrameWarp::Note { text, problem }) => {
                rows.push(line("frame warp", match text.as_str() {
                    "Ready" => "Reflex 2 已就绪".into(),
                    "Missing Frame Warp library" => "缺少 latewarp DLL".into(),
                    "NVIDIA feature failed" => "NGX 启动失败".into(),
                    "Off with frame generation" => "帧生成时已禁用".into(),
                    "Incompatible frame generation" => "不兼容帧生成".into(),
                    "Warp rejected" => "变换场被拒绝".into(),
                    "Off while stretched" => "拉伸时已关闭".into(),
                    "Calibrating mouse" => "正在校准鼠标".into(),
                    _ => chinese_warp_value("frame warp", text),
                },
                    if problem { Tone::Fixed } else { Tone::Dim }));
            }
            None => {}
        }
        let p = full.pipelines;
        rows.push(line("pipelines", p.ready.to_string(), Tone::Value));
        let waiting = p.making.saturating_add(p.queued);
        if waiting > 0 { rows.push(pipeline_progress(p.making, waiting)); }
        Panel { columns: COLUMNS, rows }
    }
}
