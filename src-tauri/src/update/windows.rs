use super::*;
use crate::files;
use ::windows::Win32::{
    Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0},
    System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
};
use std::{
    env,
    fs::File,
    io,
    os::windows::fs::OpenOptionsExt,
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};
use tempfile::TempDir;

const PREFIX: &str = ".dayline-update-";
const HELPER: &str = "Dayline-Update.exe";
const LOADER: &str = "WebView2Loader.dll";

pub(super) fn index(request: Option<(&str, &Transfer)>) -> Result<mirrors::Manifest> {
    mirrors::index(hex::decode(KEY.trim())?, request, |source, deadline| {
        let mut bytes = Vec::new();
        winhttp::get(source, "index.json", deadline, None)?
            .body
            .take(MAX_INDEX + 1)
            .read_to_end(&mut bytes)?;
        Ok(bytes)
    })
}

pub fn check(home: &Path) -> Result<Info> {
    let (_, releases, _) = index(None)?;
    Ok(Info {
        current: CURRENT,
        latest: releases[0].tag.clone(),
        versions: releases.into_iter().map(|r| r.tag).collect(),
        automatic: automatic(home),
    })
}

fn installed(root: &Path) -> Result<bool> {
    let default = PathBuf::from(env::var_os("LOCALAPPDATA").context("无法定位安装目录")?)
        .join("Programs")
        .join("Dayline");
    Ok(root.join("Uninstall.exe").is_file()
        && default.is_dir()
        && root.canonicalize()? == default.canonicalize()?)
}

pub fn download(root: &Path, tag: &str, transfer: &Transfer) -> Result<TempDir> {
    ensure!(tag != CURRENT, "已经是该版本");
    let (raw, versions, fallback) = index(Some((tag, transfer))).context("检查更新清单失败")?;
    let target = versions
        .iter()
        .find(|r| r.tag == tag)
        .context("此版本已不在更新清单中")?;
    let (name, size, sha) = target.asset(installed(root)?);
    let dir = tempfile::Builder::new()
        .prefix(PREFIX)
        .tempdir_in(root)
        .context("无法创建更新目录，请检查安装目录的写入权限")?;
    let work = dir.path();
    let mut file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(work.join(name))?;
    let path = format!("{tag}/{name}");
    let deadline = Instant::now() + Duration::from_secs(1800);
    let probe_path = path.clone();
    let source = mirrors::probe(transfer, size, fallback, move |source, limit, range| {
        winhttp::get(source, &probe_path, limit, Some(range))
    })?;
    transfer::download_verified(&mut file, transfer, size, sha, source, |source, range| {
        winhttp::get(source, &path, deadline, range)
    })
    .context("下载更新包失败")?;
    transfer.prepare()?;
    fs::write(work.join("index.json"), raw)?;
    fs::copy(env::current_exe()?, work.join(HELPER)).context("无法准备更新助手")?;
    fs::copy(root.join(LOADER), work.join(LOADER)).context("无法准备更新助手的运行库")?;
    Ok(dir)
}

// Called only after re-checking Session::idle under the launch mutex.
pub fn handoff(home: &Path, work: TempDir, tag: &str) -> Result<()> {
    let disable = version(tag)? < version(CURRENT)? && automatic(home);
    if disable {
        set_automatic(home, false)?;
    }
    let child = Command::new(work.path().join(HELPER))
        .current_dir(work.path())
        .arg(std::process::id().to_string())
        .arg(tag)
        .spawn();
    if let Err(e) = child {
        if disable {
            set_automatic(home, true)?;
        }
        return Err(e).context("无法启动更新助手");
    }
    let _ = work.keep();
    Ok(())
}

fn wait_parent(pid: u32) -> Result<()> {
    // The launcher might have already exited before the helper was scheduled.
    unsafe {
        let process = match OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            Ok(handle) => handle,
            Err(e) if e.code() == ERROR_INVALID_PARAMETER.to_hresult() => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        let result = WaitForSingleObject(process, 60_000);
        CloseHandle(process)?;
        ensure!(result == WAIT_OBJECT_0, "请退出 Dayline 后重试");
    }
    Ok(())
}

fn apply(root: &Path, work: &Path, tag: &str) -> Result<()> {
    // Reverify after process handoff and disallow writes, deletes or renames
    // of the signed package until NSIS or ZIP extraction has completed.
    let mut raw = Vec::new();
    File::open(work.join("index.json"))?
        .take(MAX_INDEX + 1)
        .read_to_end(&mut raw)?;
    let releases = verify(&raw, &hex::decode(KEY.trim())?)?;
    let target = releases.iter().find(|r| r.tag == tag).context("无效版本")?;
    let setup = installed(root)?;
    let (name, size, sha) = target.asset(setup);
    let path = work.join(name);
    files::plain(&path)?;
    let mut file = File::options().read(true).share_mode(1).open(&path)?;
    copy_verified(&mut file, io::sink(), size, sha)?;
    package::install(root, work, || {
        if setup {
            let status = Command::new(path).arg("/S").status()?;
            ensure!(status.success(), "安装程序返回 {status}");
        } else {
            package::extract(file, root)?;
        }
        Ok(())
    })
}

fn cleanup(root: &Path, name: &str) {
    if !name.starts_with(PREFIX)
        || !name[PREFIX.len()..]
            .bytes()
            .all(|c| c.is_ascii_alphanumeric())
    {
        return;
    }
    let work = root.join(name);
    if !files::plain(&work).is_ok_and(|meta| meta.is_dir()) {
        return;
    }
    // Only delete known helper files. An interrupted recovery may have left
    // a backup here which must remain available for manual restoration.
    for _ in 0..50 {
        let _ = fs::remove_file(work.join(HELPER));
        let _ = fs::remove_file(work.join(LOADER));
        if !work.join(HELPER).exists() && !work.join(LOADER).exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = fs::remove_dir(work);
}

pub fn entry() -> Result<()> {
    let exe = env::current_exe()?;
    let dir = exe.parent().context("无法定位启动器")?;
    let home =
        PathBuf::from(env::var_os("LOCALAPPDATA").context("无法定位本地应用数据")?).join("Dayline");
    files::folder(&home)?;
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(home.join("update.lock"))?;
    let mut args = env::args_os().skip(1);
    if exe
        .file_name()
        .is_some_and(|s| s.eq_ignore_ascii_case(HELPER))
    {
        let tmp = dir
            .file_name()
            .and_then(|s| s.to_str())
            .context("无效更新目录")?;
        ensure!(tmp.starts_with(PREFIX), "无效更新目录");
        let root = dir.parent().context("找不到 Dayline")?;
        files::plain(root)?;
        files::plain(dir)?;
        files::plain(&root.join("dayline.exe"))?;
        let pid = args
            .next()
            .context("缺少进程号")?
            .to_string_lossy()
            .parse()?;
        let tag = args.next().context("缺少版本号")?;
        wait_parent(pid)?;
        lock.try_lock().context("请先关闭所有 Dayline 窗口")?;
        let result = apply(root, dir, &tag.to_string_lossy());
        for name in ["index.json", SETUP, PORTABLE] {
            let _ = fs::remove_file(dir.join(name));
        }
        if result.is_err() {
            // Don't retry an automatic update in a restart loop.
            let _ = set_automatic(&home, false);
            return result.with_context(|| {
                format!("更新失败，请重新打开 Dayline。更新目录为 {}", dir.display())
            });
        }
        drop(lock);
        Command::new(root.join("dayline.exe"))
            .current_dir(root)
            .arg("--cleanup-update")
            .arg(tmp)
            .spawn()
            .context("更新完成，请手动启动 Dayline")?;
        return Ok(());
    }
    lock.try_lock_shared()
        .context("Dayline 正在更新，请稍后再试")?;
    if args.next().is_some_and(|s| s == "--cleanup-update")
        && let Some(name) = args.next().and_then(|s| s.into_string().ok())
    {
        cleanup(dir, &name);
    }
    crate::desktop::start()
}
