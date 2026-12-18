use super::*;
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::{Value, json};
use std::fs::File;
use zip::{ZipWriter, write::SimpleFileOptions};

fn release(tag: &str) -> Value {
    json!({"tag":tag,"size":3,"sha256":"ab".repeat(32),"setup_size":2,"setup_sha256":"cd".repeat(32)})
}
fn signed(doc: Value) -> (Vec<u8>, Vec<u8>) {
    let pair = Ed25519KeyPair::from_seed_unchecked(&[42; 32]).unwrap();
    let payload = serde_json::to_string_pretty(&doc).unwrap();
    let signature = hex::encode(pair.sign(payload.as_bytes()));
    (
        serde_json::to_vec(&json!({"payload":payload,"signature":signature})).unwrap(),
        pair.public_key().as_ref().to_vec(),
    )
}

#[test]
fn only_accepts_the_signed_product_and_descending_stable_versions() {
    assert_eq!(hex::decode(KEY.trim()).unwrap().len(), 32);
    let doc =
        json!({"schema":1,"product":"dayline","releases":[release("v0.1.10"),release("v0.1.2")]});
    let (bytes, key) = signed(doc.clone());
    let valid = verify(&bytes, &key).unwrap();
    assert_eq!(
        valid[0].asset(false),
        (PORTABLE, 3, "ab".repeat(32).as_str())
    );
    assert_eq!(valid[1].asset(true), (SETUP, 2, "cd".repeat(32).as_str()));
    assert!(verify(&bytes, &[0; 32]).is_err());
    let changed = String::from_utf8(bytes)
        .unwrap()
        .replace("v0.1.10", "v0.2.10");
    assert!(verify(changed.as_bytes(), &key).is_err());
    for tag in [
        "v0.1.2",
        "v0.1.1",
        "v0.1.20/../../x",
        "v0.1.20+dev",
        "v0.1.20-beta",
        "v000.1.3",
        "v65536.0.0",
    ] {
        let mut invalid = doc.clone();
        invalid["releases"][0]["tag"] = tag.into();
        let (signed, key) = signed(invalid);
        assert!(verify(&signed, &key).is_err(), "{tag}");
    }
    for (path, value) in [
        ("/schema", json!(2)),
        ("/product", json!("vodka")),
        ("/releases", json!([])),
        ("/releases/0/sha256", json!("ab")),
        ("/releases/0/size", json!(0)),
        ("/releases/0/setup_size", json!(MAX_PACKAGE + 1)),
    ] {
        let mut invalid = doc.clone();
        *invalid.pointer_mut(path).unwrap() = value;
        let (signed, key) = signed(invalid);
        assert!(verify(&signed, &key).is_err(), "{path}");
    }
}

#[test]
fn checks_actual_length_and_hash_and_remembers_opt_out() {
    let digest = hex::encode(Sha256::digest(b"abc"));
    for input in ["", "abd", "abcX", "abc"] {
        assert_eq!(
            copy_verified(input.as_bytes(), std::io::sink(), 3, &digest).is_ok(),
            input == "abc"
        );
    }
    let home = tempfile::tempdir().unwrap();
    assert!(automatic(home.path()));
    for value in [false, true] {
        set_automatic(home.path(), value).unwrap();
        assert_eq!(automatic(home.path()), value);
    }
}

fn archive(names: &[&str]) -> File {
    let mut zip = ZipWriter::new(tempfile::tempfile().unwrap());
    for name in [
        "dayline.exe",
        "WebView2Loader.dll",
        "LICENSE",
        "README.md",
        "THIRD-PARTY.md",
    ]
    .iter()
    .chain(names)
    {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(b"new").unwrap();
    }
    zip.finish().unwrap()
}

#[test]
fn zip_overlay_rejects_unsafe_paths_and_restores_old_files() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let work = tempfile::tempdir_in(root)?;
    fs::write(root.join("dayline.exe"), "previous")?;
    for name in [
        "runtimes/local.dll",
        "sessions/vodka/data/7952987A/saves/slot",
        "plugins/custom/user.asi",
    ] {
        fs::create_dir_all(root.join(name).parent().unwrap())?;
        fs::write(root.join(name), "user")?;
    }
    for name in [
        "../x",
        "/x",
        "D:/dayline.exe",
        "cores/../x",
        "cores/.",
        "cores/NUL.txt",
        "plugins/data/x",
        "plugins/x:y",
        "plugins/saves/slot",
        "plugins/..\\foo",
        "cores/one/../../x",
        "cores/x. ",
        "cores/COM1",
        "cores/X.dll",
        "runtimes/local.dll",
    ] {
        let zip = archive(&["cores/x.dll", name]);
        assert!(
            package::install(root, work.path(), || package::extract(zip, root)).is_err(),
            "{name}"
        );
        assert_eq!(fs::read(root.join("dayline.exe"))?, b"previous");
        assert!(!root.join("cores/x.dll").exists());
    }
    let zip = archive(&["cores/larp/bin/larp.exe", "plugins/kerosene/Kerosene.asi"]);
    package::install(root, work.path(), || package::extract(zip, root))?;
    assert_eq!(fs::read(root.join("dayline.exe"))?, b"new");
    for name in [
        "runtimes/local.dll",
        "sessions/vodka/data/7952987A/saves/slot",
        "plugins/custom/user.asi",
    ] {
        assert_eq!(fs::read(root.join(name))?, b"user");
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn refuses_existing_directory_links_before_any_install() -> Result<()> {
    let root = tempfile::tempdir()?;
    let work = tempfile::tempdir_in(root.path())?;
    fs::create_dir(root.path().join("plugins"))?;
    std::os::unix::fs::symlink(work.path(), root.path().join("plugins/nested"))?;
    assert!(package::install(root.path(), work.path(), || panic!("must not run")).is_err());
    Ok(())
}

#[test]
#[ignore = "set DAYLINE_VERIFY_PORTABLE=1 after packaging"]
fn real_portable_zip() -> Result<()> {
    // release.sh runs --include-ignored before staging the new payload.
    if std::env::var_os("DAYLINE_VERIFY_PORTABLE").as_deref() != Some(std::ffi::OsStr::new("1")) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    package::extract(
        File::open("../build/release/Dayline-Win64.zip")?,
        dir.path(),
    )?;
    for name in [
        "dayline.exe",
        "cores/larp/bin/larp.exe",
        "plugins/kerosene/larp/Kerosene.asi",
    ] {
        let actual = fs::read(dir.path().join(name))?;
        let expected = fs::read(Path::new("../build/payload").join(name))?;
        assert_eq!(Sha256::digest(actual), Sha256::digest(expected));
    }
    Ok(())
}

#[cfg(windows)]
#[test]
#[ignore = "set DAYLINE_LIVE_MIRRORS=1 to probe the public WinHTTP mirrors"]
fn windows_reads_signed_mirrors() -> Result<()> {
    use std::time::{Duration, Instant};

    // Keep --include-ignored packaging runs offline.
    if std::env::var("DAYLINE_LIVE_MIRRORS").as_deref() != Ok("1") {
        return Ok(());
    }
    let (_, releases, fallback) = windows::index(None)?;
    let latest = &releases[0];
    println!("Verified {} index from {fallback:?}", latest.tag);
    for installed in [true, false] {
        let (name, size, _) = latest.asset(installed);
        let path = format!("{}/{name}", latest.tag);
        let transfer = Transfer::new();
        transfer.begin(1)?;
        let probe_path = path.clone();
        let selected =
            mirrors::probe(&transfer, size, fallback, move |source, deadline, range| {
                winhttp::get(source, &probe_path, deadline, Some(range))
            })?;
        println!("{path}: selected {selected:?}");

        // Exercise Tencent even if R2 wins. A mirror may be unavailable or
        // still syncing. Compare both prefixes whenever both are reachable.
        let prefix = |source| -> Result<[u8; 1024]> {
            let deadline = Instant::now() + Duration::from_secs(15);
            let mut response = winhttp::get(source, &path, deadline, Some(0..1024))?;
            if response.content_range.is_some() {
                response.validate(&(0..1024), size)?;
            } else {
                // Some proxies ignore Range. Still read only the prefix.
                response.validate(&(0..size), size)?;
                ensure!(response.content_length == Some(size), "missing signed size");
            }
            let mut bytes = [0; 1024];
            response.body.read_exact(&mut bytes)?;
            Ok(bytes)
        };
        let mut first = None;
        for source in [selected, selected.other()] {
            match prefix(source) {
                Ok(bytes) => {
                    let magic: &[u8] = if installed { b"MZ" } else { b"PK\x03\x04" };
                    ensure!(
                        bytes.starts_with(magic),
                        "{path}: wrong header on {source:?}"
                    );
                    if let Some(previous) = first {
                        ensure!(bytes == previous, "{path}: mirror prefixes differ");
                    }
                    first = Some(bytes);
                    println!("{path}: {source:?} prefix OK, signed size {size}");
                }
                Err(error) => eprintln!("{path}: {source:?} unavailable: {error:#}"),
            }
        }
        ensure!(first.is_some(), "{path}: neither mirror served the prefix");
    }
    println!("WinHTTP smoke passed for {}", latest.tag);
    Ok(())
}
