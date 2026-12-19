    fn right(text: impl Into<String>, tone: Tone) -> Span {
        let text = text.into();
        span(COLUMNS.saturating_sub(text_columns(&text)), text, tone)
    }

    fn chinese_label(label: &str) -> &str {
        match label {
            "Limiter" => "瓶颈",
            "Render" => "渲染分辨率",
            "Output" => "输出分辨率",
            "1% low" => "1% 低帧",
            "0.1% low" => "0.1% 低帧",
            "longest" => "最慢帧",
            "busiest thread" => "最忙线程",
            "RAM" => "内存",
            "VRAM" => "显存",
            "DXGI budget" => "DXGI 预算",
            "shared" => "共享显存",
            "pipelines" => "渲染管线",
            "in progress" => "准备中",
            "frame warp" => "帧变换",
            "input age" => "输入延迟",
            "warp gpu" => "变换耗时",
            "heaps' free space" => "堆剩余空间",
            "named by no pool" => "未归类",
            "the smaller ones" => "其他小项",
            _ => label,
        }
    }

    // Keep the upstream Frame Warp state machine and its tests language independent.
    // Translate its completed rows only when rendering the Chinese panel.
    fn chinese_warp_value(label: &str, value: String) -> String {
        if label == "warp gpu" {
            return value.replace(" deg", " 度");
        }
        if label != "frame warp" {
            return value;
        }
        match value.as_str() {
            "no latewarp DLL" => "缺少 latewarp DLL",
            "NGX failed" => "NGX 启动失败",
            "off with FG (env)" => "帧生成时已禁用",
            "FG unsupported" => "不兼容帧生成",
            "field refused" => "变换场被拒绝",
            "off: stretched" => "拉伸时已关闭",
            "calibrating mouse" => "正在校准鼠标",
            "calibrating" => "正在校准",
            "Reflex 2 ready" => "Reflex 2 已就绪",
            _ => return value,
        }.into()
    }

    fn pool_name(pool: Pool) -> &'static str {
        if !zh() {
            return pool.name();
        }
        match pool {
            Pool::Streamed => "流式纹理",
            Pool::Textures => "纹理对象",
            Pool::Copies => "游戏内存副本",
            Pool::FedHeap => "图形堆",
            Pool::Geometry => "几何数据",
            Pool::RayTracing => "光线追踪",
            Pool::Bind => "绑定缓存与表",
            Pool::FrameGen => "帧生成",
            Pool::Sharpen => "锐化",
            Pool::RayReconstruction => "光线重建",
            Pool::Upload => "上传与暂存",
            Pool::ReadBack => "回读",
            Pool::Diagnostics => "诊断",
            Pool::AliasPool => "共享别名池",
        }
    }

    /// A row of a label at the left and its value at the right.
    fn line(label: &str, value: impl Into<String>, tone: Tone) -> Row {
        Row {
            band: Band::Plain,
            spans: vec![span(0, if zh() { chinese_label(label) } else { label }, Tone::Dim), right(value, tone)],
        }
    }

    fn resolution_rows([rw, rh, ow, oh]: [u32; 4]) -> [Row; 2] {
        [
            line("Render", format!("{rw} x {rh}"), Tone::Value),
            line("Output", format!("{ow} x {oh}"), Tone::Value),
        ]
    }

    /// A frame time as the rate it makes and itself, in the columns every
    /// such row shares: "<rate> fps  <time> ms", the time with a decimal
    /// under 100 ms.
    fn rate_and_time(ms: f32) -> String {
        let time = if ms < 99.95 { format!("{ms:.1}") } else { format!("{ms:.0}") };
        format!("{:>3.0} fps {time:>6} ms", 1000.0 / ms.max(0.001))
    }

    fn gb(bytes: u64) -> f64 {
        bytes as f64 / f64::from(1u32 << 30)
    }

    fn vram_rows(used: u64, target: Option<u64>, budget: u64) -> [Row; 2] {
        let tone = if used > budget { Tone::Fixed } else { Tone::Value };
        let used = gb(used);
        let usage = match target.map(gb) {
            Some(target) => {
                // Keep both figures within four columns, even on cards over 99 GB.
                let precision = usize::from(used.max(target) < 99.95);
                if zh() {
                    format!("已用 {used:.precision$}  目标 {target:.precision$} GB")
                } else {
                    format!("used {used:.precision$}  target {target:.precision$} GB")
                }
            }
            None if zh() => format!("已用 {used:.1} GB"),
            None => format!("used {used:.1} GB"),
        };
        [line("VRAM", usage, tone), line("DXGI budget", format!("{:.1} GB", gb(budget)), Tone::Value)]
    }

    /// A size as the pools' rows give it: GB with a decimal from 1 GB on,
    /// else MB.
    fn size(bytes: u64) -> String {
        if bytes >= 1 << 30 { format!("{:.1} GB", gb(bytes)) } else { format!("{} MB", bytes >> 20) }
    }

    /// A pool's colour, harmonized with the VODKA launcher theme palette.
    fn colour(pool: Pool) -> [u8; 3] {
        match pool {
            Pool::Streamed => [0xf9, 0x73, 0x16],   // Ember orange
            Pool::Textures => [0xfb, 0xbf, 0x24],   // Warm amber
            Pool::Copies => [0x4a, 0xde, 0x80],     // Ready green
            Pool::FedHeap => [0x38, 0xbd, 0xf8],    // Crisp sky
            Pool::Geometry => [0xc0, 0x84, 0xfc],   // Soft violet
            Pool::RayTracing => [0xf8, 0x71, 0x71], // Coral red
            Pool::Bind => [0x2d, 0xd4, 0xbf],       // Teal
            Pool::FrameGen => [0xf4, 0x72, 0xb6],   // Rose
            Pool::Sharpen => [0x86, 0xef, 0xac],    // Mint
            Pool::RayReconstruction => [0x81, 0x8c, 0xf8], // Periwinkle
            Pool::Upload => [0xa3, 0xe6, 0x35],     // Lime
            Pool::ReadBack => [0xd6, 0xb2, 0x8a],   // Sand
            Pool::Diagnostics => [0xa8, 0x9f, 0x96],// Warm stone
            Pool::AliasPool => [0xfd, 0xe0, 0x47],  // Bright gold
        }
    }

    /// A pool with less than this on the card has no row of its own.
    const ROW_LEAST: u64 = 64 << 20;

    /// The card's memory by the layer's pools, under the `VRAM` row: a bar
    /// of the pools and the free space of the layer's heaps stacked,
    /// largest first, and the memory no pool names after them, on a scale
    /// whose whole width is the larger of `budget` and `used` (or of what
    /// the pools hold), with a mark at the budget; then, largest first, a
    /// row for each of these of [`ROW_LEAST`] or more, its name in its
    /// colour and its size, with a bar of its share of the same scale
    /// under it; the smaller ones, whatever they are, in one row.
    fn memory(rows: &mut Vec<Row>, budget: u64, used: u64) {
        let free = super::super::free_rgb();
        let other = super::super::other_rgb();
        let unnamed_c = super::super::unnamed_rgb();
        let a = crate::hostmem::now();
        let mut parts: Vec<(&str, u64, [u8; 3])> =
            a.largest(Place::Card).into_iter().map(|(p, bytes)| (pool_name(p), bytes, colour(p))).collect();
        if a.free[Place::Card as usize] > 0 {
            parts.push(("heaps' free space", a.free[Place::Card as usize], free));
        }
        parts.sort_by_key(|&(_, bytes, _)| std::cmp::Reverse(bytes));
        let named = a.total(Place::Card);
        let unnamed = used.saturating_sub(named);
        let scale = budget.max(used).max(named).max(1);
        let share = |bytes: u64| (u128::from(bytes) * u128::from(u16::MAX) / u128::from(scale)) as u16;
        let meter = |parts: Vec<(u16, [u8; 3])>, mark: Option<u16>, thick: u8| Row {
            band: Band::Meter { parts, mark, thick },
            spans: Vec::new(),
        };
        let stacked = parts.iter().map(|&(_, bytes, c)| (share(bytes), c)).chain([(share(unnamed), unnamed_c)]).collect();
        rows.push(meter(stacked, Some(share(budget)), 4));
        if unnamed > 0 {
            let at = parts.iter().position(|p| p.1 < unnamed).unwrap_or(parts.len());
            parts.insert(at, ("named by no pool", unnamed, unnamed_c));
        }
        let small: u64 = parts.iter().filter(|p| p.1 < ROW_LEAST).map(|p| p.1).sum();
        parts.retain(|p| p.1 >= ROW_LEAST);
        if small > 0 {
            parts.push(("the smaller ones", small, other));
        }
        for (name, bytes, c) in parts {
            // The remainder's name in the panel's dim tone: its colour is
            // dimmer, as its bar's place is.
            let tone = if c == unnamed_c { Tone::Dim } else { Tone::Rgb(c) };
            let spans = vec![span(0, if zh() { chinese_label(name) } else { name }, tone), right(size(bytes), Tone::Text)];
            rows.push(Row { band: Band::Plain, spans });
            rows.push(meter(vec![(share(bytes), c)], None, 2));
        }
    }

    fn pipeline_progress(making: u64, waiting: u64) -> Row {
        let queued = waiting.saturating_sub(making);
        let label = if zh() {
            chinese_label("in progress")
        } else {
            "in progress"
        };
        let room = COLUMNS - text_columns(label) - 1;
        let mut value = if zh() {
            format!("{making} 进行中，{queued} 排队")
        } else {
            format!("{making} now, {queued} queued")
        };
        if text_columns(&value) > room {
            value = if zh() {
                format!("{making} + {queued} 排队")
            } else {
                format!("{making} + {queued} queued")
            };
        }
        if text_columns(&value) > room {
            let count = if waiting > 999_999_999 {
                "999M+".into()
            } else {
                waiting.to_string()
            };
            value = if zh() {
                format!("剩余 {count}")
            } else {
                format!("{count} left")
            };
        }
        line(label, value, Tone::Fixed)
    }
