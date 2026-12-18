//! Each worker owns a disjoint byte interval. Never append an unverified
//! range or buffer an entire response, even if a proxy ignores Range.
use super::{mirrors::Source, *};
use std::{
    fs::File,
    io::{Seek, SeekFrom},
    ops::Range,
    sync::Mutex,
    thread,
    time::Duration,
};

#[derive(Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Checking,
    Probing,
    Downloading,
    Verifying,
    Preparing,
    Cancelled,
}

#[derive(Clone, Copy, Serialize)]
pub struct Progress {
    #[serde(skip)]
    id: u32,
    phase: Phase,
    source: Option<Source>,
    downloaded: u64,
    total: u64,
    retries: u32,
}

pub struct Transfer(Mutex<Option<Progress>>);

impl Transfer {
    pub const fn new() -> Self {
        Self(Mutex::new(None))
    }

    pub fn begin(&self, id: u32) -> Result<()> {
        let mut state = self.0.lock().unwrap();
        ensure!(state.is_none(), "更新中");
        *state = Some(Progress {
            id,
            phase: Phase::Checking,
            source: None,
            downloaded: 0,
            total: 0,
            retries: 0,
        });
        Ok(())
    }

    pub fn status(&self, id: u32) -> Option<Progress> {
        self.0.lock().unwrap().filter(|p| p.id == id)
    }

    // Cancellation and the transition to verification use the same lock.
    // The caller keeps the session busy until all file writers have exited.
    pub fn cancel(&self, id: u32) -> bool {
        let mut state = self.0.lock().unwrap();
        if let Some(p) = state.as_mut()
            && p.id == id
            && matches!(
                p.phase,
                Phase::Checking | Phase::Probing | Phase::Downloading
            )
        {
            p.phase = Phase::Cancelled;
            return true;
        }
        false
    }

    pub fn finish(&self) -> bool {
        self.0
            .lock()
            .unwrap()
            .take()
            .is_some_and(|p| p.phase == Phase::Cancelled)
    }

    fn change(&self, action: impl FnOnce(&mut Progress)) -> Result<()> {
        let mut state = self.0.lock().unwrap();
        let p = state.as_mut().context("更新已结束")?;
        ensure!(p.phase != Phase::Cancelled, "已取消更新");
        action(p);
        Ok(())
    }

    pub(super) fn active(&self) -> Result<()> {
        self.change(|_| {})
    }

    pub(super) fn probing(&self, size: u64) -> Result<()> {
        self.change(|p| {
            p.phase = Phase::Probing;
            p.total = size;
        })
    }

    fn retry(&self, source: Source) -> Result<()> {
        self.change(|p| {
            p.retries += 1;
            p.source = Some(source);
        })
    }

    pub(super) fn prepare(&self) -> Result<()> {
        self.change(|p| p.phase = Phase::Preparing)
    }
}

pub(super) struct Response<R> {
    pub body: R,
    pub content_length: Option<u64>,
    // None iff HTTP 200. HTTP 206 always requires this header.
    pub content_range: Option<String>,
}

impl<R> Response<R> {
    pub(super) fn validate(&self, range: &Range<u64>, size: u64) -> Result<()> {
        if let Some(header) = &self.content_range {
            let expected = format!("bytes {}-{}/{}", range.start, range.end - 1, size);
            ensure!(header.eq_ignore_ascii_case(&expected), "更新包分段范围错误");
        } else {
            ensure!(range == &(0..size), "服务器未返回请求的分段");
        }
        ensure!(
            self.content_length
                .is_none_or(|n| n == range.end - range.start),
            "更新包大小错误"
        );
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Origin {
    Single(Source),
    Mixed,
}

struct Writer<'a> {
    origin: Origin,
    file: &'a mut File,
    // A valid full response to a resume request requires a fresh, single GET
    // after all other workers stop. Never append a 200 to a partially filled file.
    stop: Option<Result<Source>>,
}

fn part<R: Read>(
    output: &Mutex<Writer<'_>>,
    transfer: &Transfer,
    size: u64,
    mut range: Range<u64>,
    mut first: Option<Response<R>>,
    mut source: Source,
    fetch: &impl Fn(Source, Option<Range<u64>>) -> Result<Response<R>>,
) -> Result<Option<Source>> {
    let mut buf = vec![0; 128 * 1024];
    for attempt in 0..=2 {
        if attempt > 0 {
            source = source.other();
            transfer.retry(source)?;
            thread::sleep(Duration::from_millis(250 * attempt));
        }
        transfer.active()?;
        if output.lock().unwrap().stop.is_some() {
            return Ok(None);
        }
        let response = first
            .take()
            .map_or_else(|| fetch(source, Some(range.clone())), Ok);
        let mut body = match response.and_then(|response| {
            if response.content_range.is_none() && range != (0..size) {
                response.validate(&(0..size), size)?;
                return Ok(None);
            }
            response.validate(&range, size)?;
            Ok(Some(response.body.take(range.end - range.start + 1)))
        }) {
            Ok(Some(body)) => body,
            Ok(None) => return Ok(Some(source)),
            Err(_) if attempt < 2 => continue,
            Err(e) => return Err(e),
        };
        loop {
            transfer.active()?;
            let n = match body.read(&mut buf) {
                Ok(0) if range.is_empty() => return Ok(None),
                Ok(0) | Err(_) if attempt < 2 && !range.is_empty() => break,
                Ok(0) => anyhow::bail!("更新包下载不完整"),
                Err(e) => return Err(e.into()),
                Ok(n) => n,
            };
            ensure!(n as u64 <= range.end - range.start, "更新包超过签名大小");
            let mut out = output.lock().unwrap();
            if out.stop.is_some() {
                return Ok(None);
            }
            if matches!(out.origin, Origin::Single(first) if first != source) {
                out.origin = Origin::Mixed;
            }
            out.file.seek(SeekFrom::Start(range.start))?;
            out.file.write_all(&buf[..n]).context("写入更新包失败")?;
            range.start += n as u64;
            transfer.change(|p| p.downloaded += n as u64)?;
        }
    }
    unreachable!()
}

fn start(transfer: &Transfer, size: u64, source: Source) -> Result<()> {
    transfer.change(|p| {
        p.phase = Phase::Downloading;
        p.total = size;
        p.downloaded = 0;
        p.source = Some(source);
    })
}

fn receive<R: Read>(
    file: &mut File,
    transfer: &Transfer,
    size: u64,
    source: Source,
    fetch: impl Fn(Source, Option<Range<u64>>) -> Result<Response<R>> + Sync,
) -> Result<Origin> {
    start(transfer, size, source)?;
    let split = (size >= 8 << 20).then_some(0..size / 4);
    // Reuse HTTP 200 when the first request ignored Range. If both mirrors
    // reject Range, try ordinary GETs in the same order.
    let open = |source, range: Option<Range<u64>>| {
        transfer.active()?;
        let response = fetch(source, range.clone())?;
        let span = if response.content_range.is_some() {
            range.context("未请求分段")?
        } else {
            0..size
        };
        response.validate(&span, size)?;
        Ok::<_, anyhow::Error>((source, response))
    };
    let try_both = |range: Option<Range<u64>>| {
        open(source, range.clone()).or_else(|_| {
            transfer.retry(source.other())?;
            open(source.other(), range)
        })
    };
    let (source, first) = match try_both(split.clone()) {
        Err(_) if split.is_some() => {
            transfer.retry(source)?;
            try_both(None)?
        }
        result => result?,
    };
    let count = if first.content_range.is_some() { 4 } else { 1 };
    let span = |i| size * i / count..size * (i + 1) / count;
    let output = Mutex::new(Writer {
        file,
        stop: None,
        origin: Origin::Single(source),
    });
    let run = |i, initial| {
        let stop = match part(&output, transfer, size, span(i), initial, source, &fetch) {
            Ok(None) => return,
            Ok(Some(source)) => Ok(source),
            Err(e) => Err(e),
        };
        output.lock().unwrap().stop.get_or_insert(stop);
    };
    thread::scope(|scope| {
        for i in 1..count {
            let run = &run;
            if let Err(error) = thread::Builder::new().spawn_scoped(scope, move || run(i, None)) {
                output.lock().unwrap().stop.get_or_insert(Err(error.into()));
                return;
            }
        }
        // Synchronous WinHTTP handles stay on the thread that opened them.
        run(0, Some(first));
    });
    let Writer {
        stop, mut origin, ..
    } = output.into_inner().unwrap();
    if let Some(stop) = stop {
        let source = stop?;
        full(file, transfer, size, source, &fetch)?;
        origin = Origin::Single(source);
    }
    transfer.change(|p| p.phase = Phase::Verifying)?;
    Ok(origin)
}

// Never mix sources in a clean retry after a hash failure.
fn full<R: Read>(
    file: &mut File,
    transfer: &Transfer,
    size: u64,
    source: Source,
    fetch: impl Fn(Source, Option<Range<u64>>) -> Result<Response<R>>,
) -> Result<()> {
    transfer.retry(source)?;
    start(transfer, size, source)?;
    file.set_len(0)?;
    file.rewind()?;
    let response = fetch(source, None)?;
    response.validate(&(0..size), size)?;
    let mut body = response.body.take(size + 1);
    let mut buf = vec![0; 128 * 1024];
    let mut total = 0;
    loop {
        transfer.active()?;
        let n = body.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        ensure!(total <= size, "更新包超过签名大小");
        file.write_all(&buf[..n]).context("写入更新包失败")?;
        transfer.change(|p| p.downloaded = total)?;
    }
    ensure!(total == size, "更新包下载不完整");
    Ok(())
}

pub(super) fn download_verified<R: Read>(
    file: &mut File,
    transfer: &Transfer,
    size: u64,
    digest: &str,
    source: Source,
    fetch: impl Fn(Source, Option<Range<u64>>) -> Result<Response<R>> + Sync,
) -> Result<()> {
    let origin = receive(file, transfer, size, source, &fetch)?;
    let verify_file = |file: &mut File| {
        file.sync_all()
            .context("保存更新包失败，请检查剩余磁盘空间")?;
        file.rewind()?;
        copy_verified(file, std::io::sink(), size, digest)
    };
    if let Err(error) = verify_file(file) {
        if error.downcast_ref::<std::io::Error>().is_some() {
            return Err(error);
        }
        // A mixed file cannot identify which mirror supplied corrupt bytes.
        // Give each one at most one clean attempt, still under the original deadline.
        let mut clean = |candidate| {
            full(file, transfer, size, candidate, &fetch)?;
            transfer.change(|p| p.phase = Phase::Verifying)?;
            verify_file(file)
        };
        match origin {
            Origin::Single(used) => clean(used.other())?,
            Origin::Mixed => clean(source.other()).or_else(|_| clean(source))?,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, repeat};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn four_ranges_are_reassembled_before_verification() -> Result<()> {
        let transfer = Transfer::new();
        transfer.begin(7)?;
        let mut file = tempfile::tempfile()?;
        let total = (8 << 20) + 3;
        let calls = AtomicUsize::new(0);
        receive(&mut file, &transfer, total, Source::R2, |_, range| {
            let range = range.unwrap();
            calls.fetch_add(1, Ordering::Relaxed);
            let len = range.end - range.start;
            Ok(Response {
                content_range: Some(format!("bytes {}-{}/{total}", range.start, range.end - 1)),
                content_length: Some(len),
                body: repeat((range.start / (2 << 20)) as u8).take(len),
            })
        })?;
        assert_eq!(calls.load(Ordering::Relaxed), 4);
        let p = transfer.status(7).unwrap();
        assert!(p.phase == Phase::Verifying);
        assert_eq!((p.downloaded, p.total), (total, total));
        assert!(!transfer.cancel(7));
        transfer.prepare()?;
        assert!(!transfer.cancel(7));
        assert!(!transfer.finish());
        assert_eq!(file.metadata()?.len(), total);
        for i in 0..4 {
            for offset in [total * i / 4, total * (i + 1) / 4 - 1] {
                file.seek(SeekFrom::Start(offset))?;
                let mut byte = [0];
                file.read_exact(&mut byte)?;
                assert_eq!(byte[0], i as u8);
            }
        }
        Ok(())
    }

    #[test]
    fn short_stream_resumes_without_double_counting() -> Result<()> {
        let transfer = Transfer::new();
        transfer.begin(1)?;
        let mut file = tempfile::tempfile()?;
        receive(&mut file, &transfer, 5, Source::R2, |source, range| {
            let (body, content_range) = if let Some(r) = range {
                assert_eq!(source, Source::Tencent);
                assert_eq!(r, 3..5);
                assert_eq!(transfer.status(1).unwrap().downloaded, 3);
                ("de", Some("bytes 3-4/5".to_owned()))
            } else {
                ("abc", None)
            };
            Ok(Response {
                body: Cursor::new(body),
                content_length: None,
                content_range,
            })
        })?;
        let p = transfer.status(1).unwrap();
        assert_eq!((p.downloaded, p.retries), (5, 1));
        file.rewind()?;
        copy_verified(
            file,
            std::io::sink(),
            5,
            &hex::encode(Sha256::digest(b"abcde")),
        )
    }

    #[test]
    fn ignored_range_reuses_http_200_and_rejects_wrong_parts() -> Result<()> {
        let transfer = Transfer::new();
        transfer.begin(8)?;
        let mut file = tempfile::tempfile()?;
        let total = 8 << 20;
        receive(&mut file, &transfer, total, Source::R2, |_, range| {
            assert_eq!(range, Some(0..total / 4));
            Ok(Response {
                body: repeat(1).take(total),
                content_length: Some(total),
                content_range: None,
            })
        })?;
        assert_eq!(file.metadata()?.len(), total);
        for header in [
            None,
            Some("bytes 1-4/8"),
            Some("bytes 0-3/9"),
            Some("bytes 0-4/8"),
        ] {
            let response = Response {
                body: (),
                content_length: None,
                content_range: header.map(str::to_owned),
            };
            assert!(response.validate(&(0..4), 8).is_err());
        }
        for (len, data) in [(Some(3), "ab"), (None, "abc")] {
            let transfer = Transfer::new();
            transfer.begin(9)?;
            let mut out = tempfile::tempfile()?;
            assert!(
                receive(&mut out, &transfer, 2, Source::R2, |_, _| {
                    Ok(Response {
                        body: Cursor::new(data),
                        content_length: len,
                        content_range: None,
                    })
                })
                .is_err()
            );
            assert_eq!(out.metadata()?.len(), 0);
        }
        Ok(())
    }

    #[test]
    fn cancel_during_request_never_verifies_or_hands_off() -> Result<()> {
        let transfer = Transfer::new();
        transfer.begin(4)?;
        assert!(transfer.begin(5).is_err());
        assert!(!transfer.cancel(3));
        assert!(transfer.cancel(4));
        assert!(transfer.finish());
        transfer.begin(5)?;
        assert!(!transfer.cancel(4));
        let mut file = tempfile::tempfile()?;
        assert!(
            receive(&mut file, &transfer, 3, Source::R2, |_, _| {
                assert!(transfer.cancel(5));
                Ok(Response {
                    content_range: None,
                    content_length: None,
                    body: Cursor::new("abc"),
                })
            })
            .is_err()
        );
        assert_eq!(file.metadata()?.len(), 0);
        assert!(transfer.prepare().is_err());
        assert!(transfer.finish());
        assert!(transfer.status(5).is_none());
        Ok(())
    }

    fn ok(body: &'static str) -> Response<Cursor<&'static str>> {
        Response {
            content_range: None,
            content_length: None,
            body: Cursor::new(body),
        }
    }

    #[test]
    fn ignored_resume_range_discards_partial_before_full_get() -> Result<()> {
        let transfer = Transfer::new();
        transfer.begin(4)?;
        let mut file = tempfile::tempfile()?;
        let calls = AtomicUsize::new(0);
        download_verified(
            &mut file,
            &transfer,
            5,
            &hex::encode(Sha256::digest(b"abcde")),
            Source::Tencent,
            |source, range| match calls.fetch_add(1, Ordering::Relaxed) {
                0 => {
                    assert_eq!((source, range), (Source::Tencent, None));
                    Ok(ok("bad"))
                }
                1 => {
                    assert_eq!((source, range), (Source::R2, Some(3..5)));
                    Ok(ok("abcde"))
                }
                2 => {
                    assert_eq!((source, range), (Source::R2, None));
                    assert_eq!(transfer.status(4).unwrap().downloaded, 0);
                    Ok(ok("abcde"))
                }
                _ => panic!("unexpected GET"),
            },
        )?;
        let p = serde_json::to_value(transfer.status(4))?;
        assert_eq!(p["downloaded"], 5);
        assert_eq!(p["retries"], 2);
        assert_eq!(p["source"], "r2");
        assert_eq!(p["phase"], "verifying");
        Ok(())
    }

    #[test]
    fn invalid_range_or_network_error_switches_to_other_source() -> Result<()> {
        for invalid_header in [false, true] {
            let transfer = Transfer::new();
            transfer.begin(1)?;
            let mut file = tempfile::tempfile()?;
            receive(
                &mut file,
                &transfer,
                8 << 20,
                Source::R2,
                |source, range| {
                    let range = range.unwrap();
                    let len = range.end - range.start;
                    if source == Source::R2 && !invalid_header {
                        anyhow::bail!("offline");
                    }
                    Ok(Response {
                        content_range: Some(format!(
                            "bytes {}-{}/8388608",
                            range.start + u64::from(source == Source::R2),
                            range.end - 1
                        )),
                        content_length: Some(len),
                        body: repeat(1).take(len),
                    })
                },
            )?;
            let p = transfer.status(1).unwrap();
            assert_eq!(p.source, Some(Source::Tencent));
            assert_eq!(p.retries, 1);
            assert_eq!(p.downloaded, 8 << 20);
        }
        Ok(())
    }

    #[test]
    fn bad_hash_retries_clean_on_one_other_source_and_never_accepts_bad_bytes() -> Result<()> {
        for repair in [false, true] {
            let transfer = Transfer::new();
            transfer.begin(6)?;
            let mut file = tempfile::tempfile()?;
            let calls = AtomicUsize::new(0);
            let result = download_verified(
                &mut file,
                &transfer,
                3,
                &hex::encode(Sha256::digest(b"abc")),
                Source::R2,
                |source, range| {
                    assert_eq!(range, None);
                    match calls.fetch_add(1, Ordering::Relaxed) {
                        0 => {
                            assert_eq!(source, Source::R2);
                            Ok(ok("bad"))
                        }
                        1 => {
                            assert_eq!(source, Source::Tencent);
                            assert_eq!(transfer.status(6).unwrap().downloaded, 0);
                            Ok(ok(if repair { "abc" } else { "xyz" }))
                        }
                        _ => panic!("unexpected GET"),
                    }
                },
            );
            assert_eq!(calls.load(Ordering::Relaxed), 2);
            assert_eq!(result.is_ok(), repair);
            assert_eq!(
                serde_json::to_value(transfer.status(6))?["source"],
                "tencent"
            );
        }
        Ok(())
    }

    #[test]
    fn corrupt_mixed_data_recovers_without_guessing_which_source_was_bad() -> Result<()> {
        for bad_prefix in [true, false] {
            let transfer = Transfer::new();
            transfer.begin(1)?;
            let mut file = tempfile::tempfile()?;
            let calls = AtomicUsize::new(0);
            download_verified(
                &mut file,
                &transfer,
                5,
                &hex::encode(Sha256::digest(b"abcde")),
                Source::R2,
                |source, range| match calls.fetch_add(1, Ordering::Relaxed) {
                    0 => Ok(ok(if bad_prefix { "xx" } else { "ab" })),
                    1 => {
                        assert_eq!((source, range), (Source::Tencent, Some(2..5)));
                        Ok(Response {
                            content_range: Some("bytes 2-4/5".into()),
                            ..ok(if bad_prefix { "cde" } else { "xxx" })
                        })
                    }
                    2 => {
                        assert_eq!((source, range), (Source::Tencent, None));
                        Ok(ok(if bad_prefix { "abcde" } else { "abxxx" }))
                    }
                    3 => {
                        assert_eq!((source, range), (Source::R2, None));
                        Ok(ok("abcde"))
                    }
                    _ => panic!("unexpected GET"),
                },
            )?;
            assert_eq!(
                calls.load(Ordering::Relaxed),
                if bad_prefix { 3 } else { 4 }
            );
        }
        Ok(())
    }

    #[test]
    fn range_rejected_on_only_reachable_mirror_uses_ordinary_get() -> Result<()> {
        let transfer = Transfer::new();
        transfer.begin(1)?;
        let mut file = tempfile::tempfile()?;
        receive(
            &mut file,
            &transfer,
            8 << 20,
            Source::R2,
            |source, range| {
                ensure!(source == Source::Tencent, "offline");
                ensure!(range.is_none(), "HTTP 416");
                Ok(Response {
                    content_range: None,
                    content_length: None,
                    body: repeat(1).take(8 << 20),
                })
            },
        )?;
        assert_eq!(transfer.status(1).unwrap().source, Some(Source::Tencent));
        assert_eq!(file.metadata()?.len(), 8 << 20);
        Ok(())
    }
}
