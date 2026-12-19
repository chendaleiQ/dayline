//! Synchronous requests to the two fixed update mirrors. Adapted from VODKA mirror/winhttp.rs.
use super::{Source, transfer::Response};
use anyhow::{Context, Result, ensure};
use std::{ffi::c_void, io, ops::Range, ptr};
use std::{
    io::Read,
    time::{Duration, Instant},
};
use windows::{
    Win32::Networking::WinHttp::*,
    core::{Error, HRESULT, HSTRING, PCWSTR, w},
};

// Expose only the numeric Win32 error, never request URLs or proxy details.
fn failure(error: Error) -> io::Error {
    let code = error.code().0 as u32 & 0xffff;
    io::Error::other(format!("Windows error {code}"))
}

#[derive(Debug)]
struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void) -> io::Result<Self> {
        if raw.is_null() {
            return Err(failure(Error::from_win32()));
        }
        Ok(Self(raw))
    }

    fn option(&self, key: u32, value: u32) -> io::Result<()> {
        // SAFETY: these options consume one DWORD synchronously.
        unsafe { WinHttpSetOption(Some(self.0), key, Some(&value.to_ne_bytes())) }.map_err(failure)
    }

    fn header(&self, key: u32) -> windows::core::Result<u32> {
        let mut n = 0u32;
        let mut size = size_of::<u32>() as u32;
        // SAFETY: WINHTTP_QUERY_FLAG_NUMBER writes a DWORD into n.
        unsafe {
            WinHttpQueryHeaders(
                self.0,
                key | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(ptr::addr_of_mut!(n).cast()),
                &mut size,
                ptr::null_mut(),
            )?;
        }
        Ok(n)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: this is the sole owner of a valid, synchronous WinHTTP handle.
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

#[derive(Debug)]
pub(super) struct Body {
    // Declaration order ensures the request closes before its parents.
    request: Handle,
    _connection: Handle,
    _session: Handle,
    deadline: Instant,
}

impl Read for Body {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        if remaining < Duration::from_secs(12) {
            self.request.option(
                WINHTTP_OPTION_RECEIVE_TIMEOUT,
                remaining.as_millis().max(1) as u32,
            )?;
        }
        let mut n = 0;
        // SAFETY: synchronous read, with both output buffers alive for the call.
        unsafe {
            WinHttpReadData(
                self.request.0,
                buf.as_mut_ptr().cast(),
                buf.len().min(u32::MAX as usize) as u32,
                &mut n,
            )
        }
        .map_err(failure)?;
        Ok(n as usize)
    }
}

const COS_HOST: PCWSTR = w!("main-1300270325.cos.ap-shanghai.myqcloud.com");
const ORIGIN_HOST: PCWSTR = w!("codex-reset.opentunnel.asia");

fn open_request(source: Source, path: &str, deadline: Instant) -> Result<(Handle, Handle, Handle)> {
    let host = match source {
        Source::Cos => COS_HOST,
        Source::Origin => ORIGIN_HOST,
    };
    let path = HSTRING::from(format!("/dayline-updates/{path}"));
    let agent = HSTRING::from(concat!("Dayline/", env!("CARGO_PKG_VERSION")));
    // SAFETY: all pointers refer to live handles or nul-terminated strings.
    // Flags select synchronous operation, with standard Windows certificate checks.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            &agent,
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        let receive = deadline
            .saturating_duration_since(Instant::now())
            .as_millis()
            .clamp(1, 12000) as i32;
        let connect = receive.min(8000);
        WinHttpSetTimeouts(session.0, connect, connect, connect, receive).map_err(failure)?;
        // Some Windows 10 builds do not recognize the TLS 1.3 flag.
        session
            .option(
                WINHTTP_OPTION_SECURE_PROTOCOLS,
                WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3,
            )
            .or_else(|_| {
                session.option(
                    WINHTTP_OPTION_SECURE_PROTOCOLS,
                    WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2,
                )
            })?;
        let connection = Handle::new(WinHttpConnect(session.0, host, 443, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &path,
            PCWSTR::null(),
            PCWSTR::null(),
            ptr::null(),
            WINHTTP_FLAG_SECURE | WINHTTP_FLAG_REFRESH,
        ))?;
        request.option(
            WINHTTP_OPTION_REDIRECT_POLICY,
            WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
        )?;
        request.option(WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT, receive as u32)?;
        Ok((session, connection, request))
    }
}

pub(super) fn get(
    source: Source,
    path: &str,
    deadline: Instant,
    range: Option<Range<u64>>,
) -> Result<Response<Body>> {
    ensure!(Instant::now() < deadline, "下载超时");
    let headers = range.as_ref().map(|r| {
        format!("Range: bytes={}-{}\r\n", r.start, r.end - 1)
            .encode_utf16()
            .collect::<Vec<_>>()
    });
    let (session, connection, request) = open_request(source, path, deadline)?;
    // SAFETY: synchronous GET, no payload or reserved arguments.
    unsafe {
        WinHttpSendRequest(request.0, headers.as_deref(), None, 0, 0, 0).map_err(failure)?;
        WinHttpReceiveResponse(request.0, ptr::null_mut()).map_err(failure)?;
    }
    let status = request.header(WINHTTP_QUERY_STATUS_CODE).map_err(failure)?;
    let content_range = match status {
        200 => None,
        206 if range.is_some() => {
            let mut buf = [0u16; 96];
            let mut len = size_of_val(&buf) as u32;
            // SAFETY: WinHTTP takes a byte capacity and reports bytes excluding the NUL.
            unsafe {
                WinHttpQueryHeaders(
                    request.0,
                    WINHTTP_QUERY_CONTENT_RANGE,
                    PCWSTR::null(),
                    Some(buf.as_mut_ptr().cast()),
                    &mut len,
                    ptr::null_mut(),
                )
            }
            .map_err(failure)
            .context("无法读取更新包分段范围")?;
            Some(String::from_utf16(&buf[..len as usize / 2])?)
        }
        _ => anyhow::bail!("HTTP {status}"),
    };
    // Chunked responses are still bounded by the signed size.
    let content_length = match request.header(WINHTTP_QUERY_CONTENT_LENGTH) {
        Ok(n) => Some(u64::from(n)),
        Err(e) if e.code() == HRESULT::from_win32(ERROR_WINHTTP_HEADER_NOT_FOUND) => None,
        Err(e) => return Err(failure(e).into()),
    };
    Ok(Response {
        body: Body {
            request,
            _connection: connection,
            _session: session,
            deadline,
        },
        content_range,
        content_length,
    })
}
