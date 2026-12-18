use crate::{
    engine::{self, Host},
    files,
    model::{self, Config},
    plugins,
    session::Session,
};
use anyhow::Result;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn host(root: &Path, amd: bool) -> Result<Host> {
    let bin = root.join("安装目录");
    for exe in [
        "vodka/vodka.exe",
        "kovak/kovak.exe",
        "larp/bin/larp.exe",
        "larp/bin/larp-amd.exe",
        "bogdy/victory-amd.exe",
    ] {
        let path = bin.join("cores").join(exe);
        let shaders = path.parent().unwrap().join("shader-replace");
        fs::create_dir_all(&shaders)?;
        fs::write(path, "MZ")?;
        fs::write(shaders.join("stub.dxil"), "shader")?;
    }
    Host::new(bin, root.join("配置和存档"), amd)
}
fn config(root: &Path) -> Result<Config> {
    let dir = files::folder(&root.join("游戏 目录"))?;
    fs::write(dir.join("game_scarlett_master.exe"), "game fixture")?;
    let mut c = Config {
        game_dir: dir,
        ..Default::default()
    };
    let v = c.profiles.get_mut("默认").unwrap();
    for (id, val) in [
        ("console", "series-s"),
        ("resolution", "1920x1080"),
        ("frame_rate", "60"),
        ("control.jump", "Z"),
    ] {
        v.insert(id.into(), val.into());
    }
    Ok(c)
}
fn env(cmd: &Command, key: &str) -> Option<String> {
    cmd.get_envs()
        .find(|(k, _)| *k == key)?
        .1
        .map(|s| s.to_string_lossy().into_owned())
}
#[test]
fn switch_keeps_profile_and_menu_while_retargeting_native_files() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let host = host(temp.path(), true)?;
    let mut c = config(temp.path())?;
    let mut menus = BTreeSet::new();
    for (id, prefix) in [
        ("vodka", "LARP"),
        ("larp", "LARP"),
        ("kovak", "KOVAK"),
        ("bogdy", "BOGDY"),
    ] {
        c.core = id.to_owned();
        let plan = engine::prepare(&host, &c)?;
        let cmd = &plan.cmd;
        let data = PathBuf::from(env(cmd, &format!("{prefix}_DATA_DIR")).unwrap());
        assert!(data.ends_with(format!("{id}/data")));
        let controls = if id == "larp" {
            "CONTROLS_INI"
        } else {
            "MNK_BINDINGS"
        };
        let text = fs::read_to_string(env(cmd, &format!("{prefix}_{controls}")).unwrap())?;
        let title = data.join(files::TITLE);
        let settings = fs::read_to_string(title.join("settings.ini"))?;
        assert!(settings.contains("frame_rate = 60"), "{id}");
        let args = cmd
            .get_args()
            .map(|t| t.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(args[0], "run");
        assert_eq!(
            args[1],
            c.game_dir
                .join("game_scarlett_master.exe")
                .to_string_lossy()
        );
        assert!(args.contains(&"--execute".into()));
        assert_eq!(args.last().unwrap(), "-skipToIIS");
        if id == "larp" {
            assert!(
                cmd.get_program()
                    .to_string_lossy()
                    .ends_with("larp-amd.exe")
            );
            assert!(text.contains("jump = Z"));
            assert!(settings.contains("resolution = 1920x1080"));
            assert!(
                fs::read_to_string(title.join("menu_style.ini"))?.contains("console = series-s")
            );
            assert!(!args.contains(&"--console".into()));
            assert_eq!(env(cmd, "LARP_RESOLUTION"), None);
        } else {
            assert!(text.contains("X = Z"));
            assert!(args.contains(&"series-s".into()));
            assert_eq!(
                env(cmd, &format!("{prefix}_RESOLUTION")).as_deref(),
                Some("1920x1080")
            );
        }
        let menu = fs::read_to_string(env(cmd, "UNIFIED_MENU_FILE").unwrap())?;
        assert_eq!(menu.lines().count(), 26);
        assert!(!menu.contains("gpu_crash_diagnostics") && !menu.contains("stream_budget"));
        assert_eq!(
            menu.lines()
                .filter_map(|line| line.split('\t').nth(1))
                .collect::<BTreeSet<_>>()
                .len(),
            5
        );
        assert!(
            menu.lines()
                .all(|line| line.split('\t').nth(4) == Some("1"))
        );
        menus.insert(menu);
        c.save(&host.home)?;
        c = Config::load(&host.home)?;
        assert_eq!(c.values()["control.jump"], "Z");
    }
    assert_eq!(menus.len(), 1);
    assert_eq!(fs::read_dir(&c.game_dir)?.count(), 1);
    Ok(())
}
#[test]
fn menu_records_are_validated_and_only_the_selected_profile_changes() -> Result<()> {
    let mut c = Config::default();
    c.profiles.insert("备用".into(), Default::default());
    assert!(model::apply_record(
        &mut c,
        "vodka",
        "control.jump\tkey\tMouse4"
    )?);
    assert_eq!(c.values()["control.jump"], "Mouse4");
    assert!(c.profiles["备用"].is_empty());
    assert!(model::apply_record(&mut c, "larp", "control.jump\tkey\t")?);
    assert_eq!(c.values()["control.jump"], "");
    for invalid in [
        "control.jump\tkey\tX\nRT=F",
        "frame_rate\t9999",
        "control.jump\t1",
        "unknown\t0",
        "gpu_crash_diagnostics\t1",
    ] {
        assert!(model::apply_record(&mut c, "vodka", invalid).is_err());
    }
    Ok(())
}
#[test]
fn gpu_selection_does_not_change_saved_settings() -> Result<()> {
    let t = tempfile::tempdir()?;
    let h = host(t.path(), false)?;
    let mut c = config(t.path())?;
    c.core = "bogdy".into();
    assert!(engine::prepare(&h, &c).is_err());
    c.core = "larp".into();
    let cmd = engine::prepare(&h, &c)?.cmd;
    assert!(Path::new(cmd.get_program()).ends_with("larp.exe"));
    c.core = "vodka".into();
    c.profiles
        .get_mut("默认")
        .unwrap()
        .insert("frame_rate".into(), "unlimited".into());
    assert!(!engine::prepare(&h, &c)?.skipped.is_empty());
    assert_eq!(c.values()["frame_rate"], "unlimited");
    Ok(())
}
#[test]
fn mod_loading_unloads_hosts_and_protects_users_files() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let h = host(temp.path(), true)?;
    let instance = h.home.join("test");
    let mut c = config(temp.path())?;
    for filename in [
        "kerosene/larp/Kerosene.asi",
        "kerosene/larp/ViceHook.dll",
        "kerosene/larp/Kerosene/label",
        "chaos/ChaosAddon.asi",
        "vicemenu/ViceHook.dll",
        "vicemenu/ViceMenu.asi",
        "garage/scripts/garage/main.lua",
    ] {
        let path = h.root.join("plugins").join(filename);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, filename)?;
    }
    let activate =
        |c: &Config| plugins::activate(&h.root, &h.home, &instance, "larp", c).map(|r| r.0);
    c.plugins.insert("chaos".into(), true);
    let dir = activate(&c)?;
    fs::write(dir.join("Kerosene/state.ini"), "player")?;
    assert!(dir.join("ChaosAddon.asi").exists());
    c.mods = false;
    activate(&c)?;
    assert_eq!(fs::read_dir(&dir)?.count(), 0);
    c.mods = true;
    c.plugins.clear();
    c.plugins.insert("vicemenu".into(), true);
    assert!(c.validate().is_err());
    c.plugins.insert("kerosene".into(), false);
    c.plugins.insert("garage".into(), true);
    activate(&c)?;
    assert_eq!(
        fs::read_to_string(dir.join("ViceHook.dll"))?,
        "vicemenu/ViceHook.dll"
    );
    assert!(dir.join("scripts/garage/main.lua").is_file());
    assert!(!dir.join("Kerosene.asi").exists());
    fs::write(dir.join("ViceMenu.ini"), "favourites")?;
    fs::write(dir.join("ViceHook.ini"), "hotkey")?;
    fs::write(dir.join("scripts/garage/store.json"), "car")?;
    activate(&c)?;
    assert_eq!(fs::read_to_string(dir.join("ViceMenu.ini"))?, "favourites");
    c.plugins.insert("garage".into(), false);
    activate(&c)?;
    assert!(!dir.join("scripts/garage").exists());
    let mut kr = c.clone();
    kr.plugins.clear();
    activate(&kr)?;
    assert!(!dir.join("ViceMenu.ini").exists());
    assert!(!dir.join("ViceHook.ini").exists());
    fs::write(dir.join("ViceHook.ini"), "KR")?;
    c.plugins.insert("garage".into(), true);
    activate(&c)?;
    assert_eq!(fs::read_to_string(dir.join("ViceMenu.ini"))?, "favourites");
    assert_eq!(fs::read_to_string(dir.join("ViceHook.ini"))?, "hotkey");
    assert_eq!(
        fs::read_to_string(dir.join("scripts/garage/store.json"))?,
        "car"
    );
    c.plugins.clear();
    activate(&c)?;
    assert_eq!(
        fs::read_to_string(dir.join("Kerosene/state.ini"))?,
        "player"
    );
    let custom = files::folder(&temp.path().join("自定义"))?;
    fs::write(custom.join("ViceHook.dll"), "conflict")?;
    plugins::import(&h.home, &custom)?;
    c.plugins.insert("user:自定义".into(), true);
    assert!(activate(&c).is_err());
    assert_eq!(
        fs::read_to_string(dir.join("ViceHook.dll"))?,
        "kerosene/larp/ViceHook.dll"
    );
    Ok(())
}
#[test]
fn saves_copy_only_and_never_replace_progress() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let original = temp.path().join("source");
    let path = Path::new(files::TITLE).join("saves/player/save");
    fs::create_dir_all(original.join(&path).parent().unwrap())?;
    fs::write(original.join(&path), "before")?;
    fs::write(original.join(files::TITLE).join("settings.ini"), "private")?;
    let data = temp.path().join("target");
    files::import_saves(&original, &data)?;
    assert!(!data.join(files::TITLE).join("settings.ini").exists());
    fs::write(data.join(&path), "after")?;
    let backup = files::backup(&data, &temp.path().join("backups"))?;
    assert!(files::import_saves(&original, &data).is_err());
    assert_eq!(fs::read_to_string(backup.join(&path))?, "after");
    assert_eq!(fs::read_to_string(original.join(&path))?, "before");
    Ok(())
}
#[cfg(unix)]
#[test]
fn plugin_import_rejects_symlinks() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let source = files::folder(&temp.path().join("bad"))?;
    std::os::unix::fs::symlink("/tmp", source.join("plugin.asi"))?;
    assert!(plugins::import(&temp.path().join("home"), &source).is_err());
    Ok(())
}
#[cfg(unix)]
#[test]
fn running_child_reports_edits_and_exit_to_launcher() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let t = tempfile::tempdir()?;
    let h = host(t.path(), false)?;
    let c = config(t.path())?;
    let path = h.core(&c)?.path;
    fs::write(
        &path,
        "#!/bin/sh\nprintf 'control.jump\\tkey\\tK\\n' >> \"$(dirname \"$UNIFIED_MENU_FILE\")/changes.tsv\"\necho success\n",
    )?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;
    let mut s = Session::new(h)?;
    s.play(c)?;
    assert!(s.idle().is_err());
    for _ in 0..100 {
        s.poll()?;
        if !s.running() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!s.running());
    assert_eq!(s.config.values()["control.jump"], "K");
    assert_eq!(Config::load(&s.host.home)?.values()["control.jump"], "K");
    Ok(())
}

#[test]
fn native_bogdy_changes_round_trip_without_resetting_other_cores() -> Result<()> {
    let t = tempfile::tempdir()?;
    let h = host(t.path(), true)?;
    let mut c = config(t.path())?;
    c.core = "bogdy".into();
    let p = engine::prepare(&h, &c)?;
    assert_eq!(env(&p.cmd, "BOGDY_MENU_EXPERT").as_deref(), Some("0"));
    assert_eq!(
        env(&p.cmd, "VICTORY_RESOLUTION_SOURCE").as_deref(),
        Some("picked")
    );
    let mirror = p.mirror.unwrap();
    assert!(!mirror.apply(&mut c)?);
    let title = h.core(&c)?.data(&h.home).join(files::TITLE);
    let s = title.join("settings.ini");
    let b = title.join("bindings.ini");
    let original = fs::read_to_string(&s)?;
    assert!(original.contains("resolution = 1920x1080"));
    fs::write(
        &s,
        format!(
            "\u{feff}{original}\n resolution = 1280x720 ; F10\nFRAME_RATE=120\nunknown=45\nskip_intro=off\n"
        ),
    )?;
    fs::write(
        &b,
        format!("{}\nX = Home, LShift\nA=none\n", fs::read_to_string(&b)?),
    )?;
    assert!(mirror.apply(&mut c)?);
    assert_eq!(c.values()["frame_rate"], "120");
    assert_eq!(c.values()["resolution"], "1280x720");
    assert_eq!(c.values()["control.jump"], "0x24, 0xA0");
    assert_eq!(c.values()["control.sprint"], "");
    assert!(!c.skip_intro);
    assert!(!c.values().contains_key("unknown"));
    let fresh = engine::prepare(&h, &c)?.mirror.unwrap();
    fs::write(
        &s,
        format!(
            "{}\nframe_rate=default\nresolution=bad\n",
            fs::read_to_string(&s)?
        ),
    )?;
    assert!(fresh.apply(&mut c)?);
    assert!(!c.values().contains_key("frame_rate"));
    assert_eq!(c.values()["resolution"], "1280x720");
    c.core = "larp".into();
    engine::prepare(&h, &c)?;
    let title = h.core(&c)?.data(&h.home).join(files::TITLE);
    assert!(fs::read_to_string(title.join("settings.ini"))?.contains("resolution = 1280x720"));
    Ok(())
}

#[test]
#[ignore = "requires staged upstream engines and plugins"]
fn packaged_engines_and_plugin_combinations() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../build/payload")
        .canonicalize()?;
    let t = tempfile::tempdir()?;
    for amd in [true, false] {
        let h = Host::new(root.clone(), t.path().join(format!("运行 {amd}")), amd)?;
        let mut c = config(t.path())?;
        for core in h.cores() {
            if core.base == "bogdy" && !amd {
                assert!(!core.available);
                continue;
            }
            assert!(core.available);
            c.core = core.id.clone();
            let hash = engine::exe_hash(&core.path)?;
            if core.base == "bogdy" {
                assert_eq!(
                    hash,
                    "8c6a7cb6ed12abf28eaeeb76273eddf9e7939765c4cc6cdb3addc8f69da16e4c"
                );
            }
            for (trainer, addon, file) in [
                ("kerosene", "chaos", "ChaosAddon.asi"),
                ("vicemenu", "garage", "scripts/garage/main.lua"),
                ("bogdymenu", "", "BogdyMenu.asi"),
            ] {
                if trainer == "bogdymenu" && core.base != "bogdy" {
                    continue;
                }
                c.plugins.clear();
                c.plugins.insert("kerosene".into(), false);
                c.plugins.insert(trainer.into(), true);
                if !addon.is_empty() {
                    c.plugins.insert(addon.into(), true);
                }
                c.mods = true;
                let plan = engine::prepare(&h, &c)?;
                assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
                assert!(core.instance(&h.home).join("active").join(file).is_file());
                assert_eq!(
                    fs::read_to_string(plan.changes.with_file_name("menu.tsv"))?
                        .lines()
                        .count(),
                    26
                );
                engine::exe_hash(&core.instance(&h.home).join("active/ViceHook.dll"))?;
                c.mods = false;
                engine::prepare(&h, &c)?;
                assert_eq!(
                    fs::read_dir(core.instance(&h.home).join("active"))?.count(),
                    0
                );
            }
        }
    }
    Ok(())
}

#[test]
fn single_key_projection_keeps_secondary_bindings_in_the_profile() -> Result<()> {
    let t = tempfile::tempdir()?;
    let h = host(t.path(), true)?;
    let mut c = config(t.path())?;
    c.profiles
        .get_mut("默认")
        .unwrap()
        .insert("control.shoot_key".into(), "Mouse4, Mouse5".into());
    c.core = "larp".into();
    let larp = engine::prepare(&h, &c)?;
    assert!(
        fs::read_to_string(env(&larp.cmd, "LARP_CONTROLS_INI").unwrap())?
            .lines()
            .any(|l| l == "shoot_key = Mouse4")
    );
    c.core = "vodka".into();
    let vodka = engine::prepare(&h, &c)?;
    assert!(
        fs::read_to_string(env(&vodka.cmd, "LARP_MNK_BINDINGS").unwrap())?
            .contains("RT = Mouse4, Mouse5")
    );
    assert!(model::apply_record(&mut c, "vodka", "control.jump\tkey\tF10").is_err());
    Ok(())
}

#[cfg(unix)]
#[test]
fn bogdy_only_imports_the_completed_sessions_changes() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let t = tempfile::tempdir()?;
    let h = host(t.path(), true)?;
    let mut c = config(t.path())?;
    c.core = "bogdy".into();
    let path = h.core(&c)?.path;
    let mut s = Session::new(h)?;
    for code in [1, 0] {
        fs::write(
            &path,
            format!(
                r#"#!/bin/sh
printf '\nFRAME_RATE = 120\n' >> "$BOGDY_DATA_DIR/7952987A/settings.ini"
printf '\nX=RCtrl\n' >> "$BOGDY_MNK_BINDINGS"
exit {code}
"#
            ),
        )?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;
        s.play(c.clone())?;
        for _ in 0..100 {
            s.poll()?;
            if !s.running() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!s.running());
        let saved = Config::load(&s.host.home)?;
        assert_eq!(
            saved.values()["frame_rate"],
            if code == 0 { "120" } else { "60" }
        );
        assert_eq!(
            saved.values()["control.jump"],
            if code == 0 { "0xA3" } else { "Z" }
        );
        assert_eq!(saved.values()["resolution"], "1920x1080");
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn bogdy_companion_updates_bindings_and_preserves_confirmed_choices_on_exit() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir()?;
    let h = host(temp.path(), true)?;
    let mut c = config(temp.path())?;
    c.core = "bogdy".into();
    let core = h.core(&c)?;
    let exe = &core.path;
    let mut session = Session::new(h)?;
    // The stand-in engine can only observe the new binding after the launcher
    // synchronizes the journal. It then writes back an older graphics setting.
    fs::write(
        exe,
        r#"#!/bin/sh
n=0
until grep -q 'X = Mouse4' "$BOGDY_MNK_BINDINGS"; do
    n=$((n+1))
    if [ "$n" -gt 130 ]; then exit 5; fi
    sleep .02
done
printf '\nresolution=1280x720\nframe_rate=30\n' >> "$BOGDY_DATA_DIR/7952987A/settings.ini"
"#,
    )?;
    fs::set_permissions(exe, fs::Permissions::from_mode(0o755))?;
    session.play(c)?;
    let resolution = model::catalog()
        .iter()
        .find(|r| r.id == "resolution")
        .unwrap();
    let pos = resolution
        .choices
        .iter()
        .position(|r| r.value == "2560x1440")
        .unwrap();
    fs::write(
        core.instance(&session.host.home).join("changes.tsv"),
        format!("resolution\t{pos}\ncontrol.jump\tkey\tMouse4\n"),
    )?;
    for _ in 0..320 {
        session.poll()?;
        if !session.running() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!session.running());
    let saved = Config::load(&session.host.home)?;
    assert_eq!(saved.values()["resolution"], "2560x1440");
    assert_eq!(saved.values()["frame_rate"], "30");
    assert_eq!(saved.values()["control.jump"], "Mouse4");
    let next = engine::prepare(&session.host, &saved)?;
    assert_eq!(
        env(&next.cmd, "BOGDY_RESOLUTION").as_deref(),
        Some("2560x1440")
    );
    Ok(())
}
