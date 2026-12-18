//! The mirrors are transport choices only. A single verified envelope supplies
//! both the expected digest and the exact index the installer will reverify.
use super::{transfer::Response, *};
use std::{
    ops::Range,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Source {
    R2,
    Tencent,
}

impl Source {
    pub(super) fn other(self) -> Self {
        match self {
            Self::R2 => Self::Tencent,
            Self::Tencent => Self::R2,
        }
    }
}

// Neither worker borrows the transfer or the destination file. A slow DNS or
// proxy call may outlive the race, but cannot block handoff or a new session.
fn parallel<T: Send + 'static>(
    work: impl Fn(Source, &mpsc::Sender<T>) + Send + Sync + 'static,
) -> Result<mpsc::Receiver<T>> {
    let (tx, rx) = mpsc::channel();
    let work = Arc::new(work);
    for source in [Source::R2, Source::Tencent] {
        let (tx, work) = (tx.clone(), work.clone());
        thread::Builder::new().spawn(move || work(source, &tx))?;
    }
    Ok(rx)
}

fn next<T>(
    rx: &mpsc::Receiver<T>,
    deadline: Instant,
    transfer: Option<&transfer::Transfer>,
) -> Result<Option<T>> {
    loop {
        if let Some(transfer) = transfer {
            transfer.active()?;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(None);
        }
        match rx.recv_timeout(remaining.min(Duration::from_millis(100))) {
            Ok(value) => return Ok(Some(value)),
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(None),
        }
    }
}

pub(super) type Manifest = (Vec<u8>, Vec<Release>, Source);

pub(super) fn index(
    key: Vec<u8>,
    request: Option<(&str, &transfer::Transfer)>,
    fetch: impl Fn(Source, Instant) -> Result<Vec<u8>> + Send + Sync + 'static,
) -> Result<Manifest> {
    let mut deadline = Instant::now() + Duration::from_secs(15);
    let rx = parallel(move |source, tx| {
        let result = fetch(source, deadline).and_then(|bytes| {
            let releases = verify(&bytes, &key)?;
            let latest = version(&releases[0].tag)?;
            Ok(((latest, source == Source::R2), (bytes, releases, source)))
        });
        let _ = tx.send(result);
    })?;
    let mut best: Option<((Version, bool), Manifest)> = None;
    let mut error = anyhow::anyhow!("检查更新超时");
    while let Some(result) = next(&rx, deadline, request.map(|(_, transfer)| transfer))? {
        match result {
            Err(e) => error = e,
            Ok((rank, manifest)) => {
                // Give the other mirror a chance to report a newer signed
                // version. Do not shorten the wait for a missing requested tag.
                if request.is_none_or(|(tag, _)| manifest.1.iter().any(|r| r.tag == tag)) {
                    deadline = deadline.min(Instant::now() + Duration::from_millis(1500));
                }
                if best.as_ref().is_none_or(|(current, _)| rank > *current) {
                    best = Some((rank, manifest));
                }
            }
        }
    }
    best.map(|(_, manifest)| manifest).ok_or(error)
}

const SAMPLE: u64 = 256 * 1024;

pub(super) fn probe<R: Read>(
    transfer: &transfer::Transfer,
    size: u64,
    fallback: Source,
    fetch: impl Fn(Source, Instant, Range<u64>) -> Result<Response<R>> + Send + Sync + 'static,
) -> Result<Source> {
    transfer.probing(size)?;
    let deadline = Instant::now() + Duration::from_secs(3);
    let limit = size.min(SAMPLE);
    let rx = parallel(move |source, tx| {
        let Ok(response) = fetch(source, deadline, 0..limit) else {
            let _ = tx.send((source, None));
            return;
        };
        // Some proxies ignore Range. Bound the read even for a full 200.
        let end = if response.content_range.is_some() {
            limit
        } else {
            size
        };
        if response.validate(&(0..end), size).is_err() {
            let _ = tx.send((source, None));
            return;
        }
        let mut input = response.body.take(limit);
        let mut buf = [0; 32 * 1024];
        while Instant::now() < deadline {
            match input.read(&mut buf) {
                Ok(0) | Err(_) => {
                    let _ = tx.send((source, None));
                    break;
                }
                Ok(_) => {
                    let count = limit - input.limit();
                    if tx.send((source, Some(count))).is_err() || count == limit {
                        break;
                    }
                }
            }
        }
    })?;
    // Equal byte budgets and a common start/deadline measure actual delivery,
    // including connection setup. Partial reads still rank very slow links.
    // None means definite failure (e.g. 404). Some(0) may still be connecting.
    let (mut r2, mut tencent) = (Some(0), Some(0));
    while let Some((source, count)) = next(&rx, deadline, Some(transfer))? {
        if count == Some(limit) {
            transfer.active()?;
            return Ok(source);
        }
        match source {
            Source::R2 => r2 = count,
            Source::Tencent => tencent = count,
        }
    }
    transfer.active()?;
    Ok(prefer(r2, tencent, fallback))
}

fn prefer(r2: Option<u64>, tencent: Option<u64>, fallback: Source) -> Source {
    match r2.cmp(&tencent) {
        std::cmp::Ordering::Greater => Source::R2,
        std::cmp::Ordering::Less => Source::Tencent,
        // No clear winner. Use the mirror that served the chosen signed index.
        std::cmp::Ordering::Equal => fallback,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use serde_json::json;
    use std::{io::repeat, sync::Barrier};

    fn envelope(pair: &Ed25519KeyPair, tag: &str) -> Vec<u8> {
        let payload = json!({
            "schema": 1, "product": "dayline", "releases": [{
                "tag": tag, "size": 1, "sha256": "ab".repeat(32),
                "setup_size": 2, "setup_sha256": "cd".repeat(32)
            }]
        })
        .to_string();
        let signature = hex::encode(pair.sign(payload.as_bytes()));
        json!({"payload": payload, "signature": signature})
            .to_string()
            .into_bytes()
    }

    #[test]
    fn newer_verified_index_wins_and_forged_index_never_masks_the_other() -> Result<()> {
        let pair = Ed25519KeyPair::from_seed_unchecked(&[38; 32]).unwrap();
        let forged = Ed25519KeyPair::from_seed_unchecked(&[39; 32]).unwrap();
        for newer in [Source::R2, Source::Tencent] {
            for valid in [true, false] {
                let old = envelope(&pair, "v0.1.9");
                let new = envelope(if valid { &pair } else { &forged }, "v0.1.10");
                let expected = if valid { new.clone() } else { old.clone() };
                let barrier = Barrier::new(2);
                let (bytes, releases, fallback) =
                    index(pair.public_key().as_ref().to_vec(), None, move |s, _| {
                        barrier.wait();
                        if s == newer {
                            thread::sleep(Duration::from_millis(15));
                            Ok(new.clone())
                        } else {
                            Ok(old.clone())
                        }
                    })?;
                assert_eq!(bytes, expected);
                assert_eq!(fallback, if valid { newer } else { newer.other() });
                assert_eq!(releases[0].tag, if valid { "v0.1.10" } else { "v0.1.9" });
            }
        }
        let bad = envelope(&forged, "v9.9.9");
        assert!(
            index(pair.public_key().as_ref().to_vec(), None, move |_, _| Ok(
                bad.clone()
            ))
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn probe_times_body_delivery_and_bounds_ignored_ranges() -> Result<()> {
        struct Sample {
            slow: bool,
            count: u64,
        }
        impl Read for Sample {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                if self.slow {
                    thread::sleep(Duration::from_millis(50));
                }
                self.count += buf.len() as u64;
                assert!(self.count <= SAMPLE);
                Ok(buf.len())
            }
        }
        for fast in [Source::R2, Source::Tencent] {
            let transfer = transfer::Transfer::new();
            transfer.begin(1)?;
            let barrier = Barrier::new(2);
            let selected = probe(&transfer, 8 << 20, fast.other(), move |source, _, range| {
                assert_eq!(range, 0..SAMPLE);
                barrier.wait();
                Ok(Response {
                    content_length: Some(8 << 20),
                    content_range: None,
                    body: Sample {
                        slow: source != fast,
                        count: 0,
                    },
                })
            })?;
            assert_eq!(selected, fast);
            let p = serde_json::to_value(transfer.status(1))?;
            assert_eq!(p["phase"], "probing");
            assert!(p["source"].is_null());
            assert_eq!(p["downloaded"], 0);
        }
        Ok(())
    }

    #[test]
    fn probe_skips_malformed_headers_and_defaults_to_r2_when_both_unavailable() -> Result<()> {
        let transfer = transfer::Transfer::new();
        transfer.begin(1)?;
        for valid in [true, false] {
            let selected = probe(&transfer, 100, Source::R2, move |source, _, _| {
                Ok(Response {
                    content_length: Some(100),
                    content_range: Some(
                        if valid && source == Source::Tencent {
                            "bytes 0-99/100"
                        } else {
                            "bytes 1-100/100"
                        }
                        .into(),
                    ),
                    body: repeat(0),
                })
            })?;
            assert_eq!(selected, if valid { Source::Tencent } else { Source::R2 });
        }
        Ok(())
    }

    #[test]
    fn partial_probes_and_failed_hosts_do_not_mask_the_reachable_mirror() {
        use Source::*;
        assert_eq!(prefer(None, Some(0), R2), Tencent);
        assert_eq!(prefer(Some(0), None, Tencent), R2);
        assert_eq!(prefer(Some(123), Some(234), R2), Tencent);
        assert_eq!(prefer(Some(0), Some(0), Tencent), Tencent);
        assert_eq!(prefer(None, None, Tencent), Tencent);
    }

    #[test]
    fn cancel_while_probing_leaves_no_progress_in_next_session() -> Result<()> {
        let transfer = Arc::new(transfer::Transfer::new());
        transfer.begin(2)?;
        let signal = transfer.clone();
        let result = probe(&transfer, 100, Source::R2, move |_, _, _| {
            signal.cancel(2);
            Ok(Response {
                content_range: None,
                content_length: None,
                body: repeat(0),
            })
        });
        assert!(result.is_err());
        assert!(transfer.finish());
        transfer.begin(3)?;
        let p = serde_json::to_value(transfer.status(3))?;
        assert_eq!(p["phase"], "checking");
        assert!(p["source"].is_null());
        Ok(())
    }
}
