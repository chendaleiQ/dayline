//! Each worker owns a disjoint byte interval. Never append an unverified
//! range or buffer an entire response, even if a proxy ignores Range.
use super::*;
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
    // The caller keeps the session busy until every WinHTTP worker has exited.
    pub fn cancel(&self, id: u32) -> bool {
        let mut state = self.0.lock().unwrap();
        if let Some(p) = state.as_mut()
            && p.id == id
            && matches!(p.phase, Phase::Checking | Phase::Downloading)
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
    fn validate(&self, range: &Range<u64>, size: u64) -> Result<()> {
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

struct Writer<'a> {
    file: &'a mut File,
    error: Option<anyhow::Error>,
}

fn part<R: Read>(
    output: &Mutex<Writer<'_>>,
    transfer: &Transfer,
    size: u64,
    mut range: Range<u64>,
    mut first: Option<Response<R>>,
    fetch: &impl Fn(Option<Range<u64>>) -> Result<Response<R>>,
) -> Result<()> {
    let mut buf = vec![0; 128 * 1024];
    for attempt in 0..=2 {
        if attempt > 0 {
            transfer.change(|p| p.retries += 1)?;
            thread::sleep(Duration::from_millis(250 * attempt));
        }
        transfer.change(|_| {})?;
        if output.lock().unwrap().error.is_some() {
            return Ok(());
        }
        let response = match first.take().map_or_else(|| fetch(Some(range.clone())), Ok) {
            Ok(response) => response,
            Err(_) if attempt < 2 => continue,
            Err(e) => return Err(e),
        };
        response.validate(&range, size)?;
        let mut body = response.body.take(range.end - range.start + 1);
        loop {
            transfer.change(|_| {})?;
            let n = match body.read(&mut buf) {
                Ok(0) if range.is_empty() => return Ok(()),
                Ok(0) | Err(_) if attempt < 2 && !range.is_empty() => break,
                Ok(0) => anyhow::bail!("更新包下载不完整"),
                Err(e) => return Err(e.into()),
                Ok(n) => n,
            };
            ensure!(n as u64 <= range.end - range.start, "更新包超过签名大小");
            let mut out = output.lock().unwrap();
            if out.error.is_some() {
                return Ok(());
            }
            out.file.seek(SeekFrom::Start(range.start))?;
            out.file.write_all(&buf[..n]).context("写入更新包失败")?;
            range.start += n as u64;
            transfer.change(|p| p.downloaded += n as u64)?;
        }
    }
    unreachable!()
}

pub(super) fn receive<R: Read>(
    file: &mut File,
    transfer: &Transfer,
    size: u64,
    fetch: impl Fn(Option<Range<u64>>) -> Result<Response<R>> + Sync,
) -> Result<()> {
    transfer.change(|p| {
        p.phase = Phase::Downloading;
        p.total = size;
    })?;
    let output = Mutex::new(Writer { file, error: None });
    let split = (size >= 8 << 20).then_some(0..size / 4);
    // Probe with the first useful interval, reusing a full response if Range
    // is ignored. Servers rejecting the header can still serve a normal GET.
    let first = fetch(split.clone()).or_else(|_| {
        transfer.change(|p| p.retries += 1)?;
        fetch(None)
    })?;
    let count = if split.is_some() && first.content_range.is_some() {
        4
    } else {
        1
    };
    let span = |i| size * i / count..size * (i + 1) / count;
    first.validate(&span(0), size)?;
    let run = |i, initial| {
        if let Err(error) = part(&output, transfer, size, span(i), initial, &fetch) {
            output.lock().unwrap().error.get_or_insert(error);
        }
    };
    thread::scope(|scope| {
        for i in 1..count {
            let run = &run;
            if let Err(error) = thread::Builder::new().spawn_scoped(scope, move || run(i, None)) {
                output.lock().unwrap().error.get_or_insert(error.into());
                return;
            }
        }
        // Synchronous WinHTTP handles stay on the thread that opened them.
        run(0, Some(first));
    });
    if let Some(error) = output.into_inner().unwrap().error {
        return Err(error);
    }
    transfer.change(|p| p.phase = Phase::Verifying)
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
        receive(&mut file, &transfer, total, |range| {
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
        receive(&mut file, &transfer, 5, |range| {
            let (body, content_range) = if let Some(r) = range {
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
        receive(&mut file, &transfer, total, |range| {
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
                receive(&mut out, &transfer, 2, |_| {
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
            receive(&mut file, &transfer, 3, |_| {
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
}
