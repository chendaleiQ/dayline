    impl Sampler {
        fn panel(&self) -> Panel {
            self.panel_for(crate::dlss::dispatch_sizes())
        }

        fn panel_for(&self, sizes: Option<[u32; 4]>) -> Panel {
            // The title's frames: the last second's rate, large, and its
            // frame time; after the rate, in brackets, what the swap chain
            // was given while frame generation runs.
            let each = crate::dlssfg::generated_each();
            let xess = crate::xefg::status().map(|(_, shown_each)| shown_each);
            let shown = match (self.presents.front(), self.presents.back()) {
                (Some(&(t0, c0)), Some(&(t1, c1))) if (each > 0 || xess.is_some()) && t1 > t0 => {
                    let rate = (c1 - c0) as f64 / t1.duration_since(t0).as_secs_f64();
                    Some(match xess {
                        Some(shown_each) => rate * f64::from(shown_each),
                        None => rate,
                    })
                }
                _ => None,
            };
            let (mut n, mut sum) = (0u32, 0.0f32);
            // At high frame rates the graph covers less than one second.
            for &ms in self.minute.iter().rev() {
                if sum >= RATE_OVER_MS {
                    break;
                }
                (n, sum) = (n + 1, sum + ms);
            }
            let longest = self.times.iter().copied().fold(0.0f32, f32::max);
            let mut head = Vec::new();
            if n > 0 {
                let rate = format!("{:.0}", n as f32 * 1000.0 / sum);
                let mut after = rate.chars().count() as u16 * 2 + 1;
                head.push(span(0, rate, Tone::Heading));
                if let Some(shown) = shown {
                    let shown = format!("({shown:.0})");
                    let width = shown.chars().count() as u16;
                    head.push(span(after, shown, Tone::Rgb(super::super::ok_rgb())));
                    after += width + 1;
                }
                head.push(span(after, "fps", Tone::Dim));
                head.push(right(format!("{:.1} ms", sum / n as f32), Tone::Value));
            } else {
                head.push(span(0, "-", Tone::Dim));
                head.push(span(3, "fps", Tone::Dim));
            }
            let mut rows = vec![Row { band: Band::Head, spans: head }];
            if let Some(sizes) = sizes {
                rows.extend(resolution_rows(sizes));
            }
            if Size::of(self.toggles) == Size::Simple {
                if let Some([one, _, _]) = super::frame_lows(self.minute.iter().copied()) {
                    rows.push(line("1% low", rate_and_time(one), Tone::Value));
                } else {
                    rows.push(line("1% low", "-", Tone::Dim));
                }
                return Panel { columns: COLUMNS, rows };
            }
            // The frames' times, a bar each, the top of the graph the
            // longest (at least 33.3 ms, a frame at 30 fps); one more than
            // half again as long as the median is a hitch.
            let mut sorted: Vec<f32> = self.times.iter().copied().collect();
            sorted.sort_by(f32::total_cmp);
            let median = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
            let top = longest.max(1000.0 / 30.0);
            let bars = self
                .times
                .iter()
                .map(|&ms| {
                    let tone = if ms > 1.5 * median { Tone::Fixed } else { Tone::Value };
                    ((ms / top * 255.0).clamp(0.0, 255.0) as u8, tone)
                })
                .collect();
            rows.push(Row {
                band: Band::Bars(bars),
                spans: Vec::new(),
            });
            // The last minute's frames: the slowest hundredth and the
            // slowest thousandth of them, each as the mean of those
            // frames' times (at least one frame), and the longest.
            if let Some([one, tenth, longest]) = super::frame_lows(self.minute.iter().copied()) {
                rows.push(line("1% low", rate_and_time(one), Tone::Value));
                rows.push(line("0.1% low", rate_and_time(tenth), Tone::Value));
                rows.push(line("longest", rate_and_time(longest), Tone::Dim));
            } else {
                for label in ["1% low", "0.1% low", "longest"] {
                    rows.push(line(label, "-", Tone::Dim));
                }
            }
            // The card's last second, from the frame line.
            let [busy, copied] = [&BUSY, &COPIED].map(|v| f32::from_bits(v.load(Ordering::Relaxed)));
            if !busy.is_nan() {
                let unit = if zh() { "MB/帧" } else { "MB/frame" };
                rows.push(line("GPU", format!("{busy:.0}%  {copied:.0} {unit}"), Tone::Value));
            }
            // The processors: this process's share of all of them, and the
            // whole PC's (near 100% the PC is the limit, not the card).
            if let Some((own, pc, busiest)) = super::cpu_percent() {
                let tone = if pc >= 90.0 { Tone::Fixed } else { Tone::Value };
                let system = if zh() { "整机" } else { "PC" };
                rows.push(line("CPU", format!("{own:.0}%  {system} {pc:.0}%"), tone));
                if let Some(busiest) = busiest {
                    let tone = if busiest >= 90.0 { Tone::Fixed } else { Tone::Value };
                    rows.push(line("busiest thread", format!("{busiest:.0}%"), tone));
                } else {
                    rows.push(line("busiest thread", "-", Tone::Dim));
                }
            }
            // Memory: the process's private memory in the PC's physical
            // memory (`crate::host::private_resident`); the card's own memory in
            // use, the target the layer aims to stay under
            // (`crate::cardmem`) and the budget, then that memory by the
            // layer's pools ([`memory`]); and the PC's memory shared with
            // the card once it is used.
            rows.push(line("RAM", format!("{:.1} GB", gb(crate::host::private_resident())), Tone::Value));
            if let Some(g) = crate::host::host().and_then(|h| h.video_memory_groups()) {
                let target = crate::cardmem::figures().map(|f| f.target());
                rows.extend(vram_rows(g[0][1], target, g[0][0]));
                memory(&mut rows, g[0][0], g[0][1]);
                if g[1][1] >= 1 << 29 {
                    let tone = if g[1][1] > g[1][0] { Tone::Fixed } else { Tone::Value };
                    rows.push(line("shared", format!("{:.1} / {:.1} GB", gb(g[1][1]), gb(g[1][0])), tone));
                }
            }
            // Reflex 2 Frame Warp metrics (only shown in the expanded panel when enabled).
            if let Some(fw) = crate::framewarp::overlay_stats() {
                for (label, value, tone) in framewarp_rows(fw) {
                    let value = if zh() { chinese_warp_value(label, value) } else { value };
                    rows.push(line(label, value, tone));
                }
            }
            // Host pipelines made and loaded so far; and, while any is being
            // made, those being made now and those queued behind them (the
            // queue's count holds both).
            let [made, loaded, making, waiting] = crate::pipeline::host_counts();
            rows.push(line("pipelines", format!("{}", made + loaded), Tone::Value));
            if waiting > 0 {
                rows.push(pipeline_progress(making, waiting));
            }
            Panel { columns: COLUMNS, rows }
        }
    }
