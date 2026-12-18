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
    for (id, prefix) in [("vodka", "LARP"), ("larp", "LARP"), ("kovak", "KOVAK")] {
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
        assert_eq!(menu.lines().count(), 28);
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
fn larp_auxiliary_buttons_are_configurable_without_replacing_shared_keys() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let host = host(temp.path(), false)?;
    let mut c = config(temp.path())?;
    c.core = "larp".into();
    let controls = |c: &Config| -> Result<String> {
        let plan = engine::prepare(&host, c)?;
        Ok(fs::read_to_string(
            env(&plan.cmd, "LARP_CONTROLS_INI").unwrap(),
        )?)
    };
    let extra = [
        ("melee", "Mouse4, B"),
        ("confirm", "K"),
        ("cancel", "J"),
        ("pause", "P"),
        ("map", "M"),
    ];
    let initial = controls(&c)?;
    for (key, value) in extra {
        assert!(initial.lines().any(|l| l == format!("{key} = none")));
        c.profiles
            .get_mut("默认")
            .unwrap()
            .insert(format!("control.{key}"), value.into());
    }
    c.core = "vodka".into();
    let vodka = engine::prepare(&host, &c)?;
    let other = fs::read_to_string(env(&vodka.cmd, "LARP_MNK_BINDINGS").unwrap())?;
    c.save(&host.home)?;
    let mut c = Config::load(&host.home)?;
    c.core = "larp".into();
    let bound = controls(&c)?;
    for (key, value) in extra {
        assert!(!other.lines().any(|l| l.starts_with(&format!("{key} ="))));
        assert!(bound.lines().any(|l| l == format!("{key} = {value}")));
        c.profiles
            .get_mut("默认")
            .unwrap()
            .insert(format!("control.{key}"), String::new());
    }
    for shared in ["jump = Z", "sprint = Shift, Enter", "reload = R, Backspace"] {
        assert!(bound.lines().any(|l| l == shared));
    }
    assert_eq!(controls(&c)?, initial);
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
    let activate = |c: &Config| plugins::activate(&h.root, &h.home, &instance, c).map(|r| r.0);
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
fn retired_core_profiles_fall_back_without_moving_saves_or_losing_settings() -> Result<()> {
    for selected in ["bogdy", "local-0123456789abcdef", "larp"] {
        let temp = tempfile::tempdir()?;
        let host = host(temp.path(), true)?;
        let home = &host.home;
        let external = home.join("external.json");
        let old_exe = temp.path().join("victory-amd.exe");
        fs::write(&old_exe, "old binary")?;
        model::store(
            &external,
            &[engine::External {
                path: old_exe.clone(),
                sha: "0123456789abcdef".repeat(4),
                base: "bogdy".into(),
                managed_mods: true,
            }],
        )?;
        let old_external = fs::read(&external)?;
        let mut host = Host::new(host.root, host.home, true)?;
        assert!(host.import(&old_exe).is_err());
        let mut c = config(temp.path())?;
        c.core = selected.into();
        c.plugins.insert("kerosene".into(), false);
        c.plugins.insert("bogdymenu".into(), true);
        for (id, value) in [
            ("frame_rate", "unlimited"),
            ("resolution", "3840x1600"),
            ("ultrawide", "auto"),
            ("hdr", "auto"),
            ("pad_a", "B"),
            ("fps_mode", "max"),
        ] {
            c.profiles
                .get_mut("默认")
                .unwrap()
                .insert(id.into(), value.into());
        }
        c.profiles.insert(
            "备用".into(),
            model::Values::from([
                ("frame_rate".into(), "120".into()),
                ("resolution".into(), "2560x1080".into()),
            ]),
        );
        let file = host.home.join("config.json");
        model::store(&file, &c)?;
        let old_config = fs::read(&file)?;
        let sessions = host.home.join("sessions");
        let save = sessions
            .join(selected)
            .join("data")
            .join(files::TITLE)
            .join("saves/player");
        fs::create_dir_all(save.parent().unwrap())?;
        fs::write(&save, "progress")?;
        let session = Session::new(host)?;
        let config = &session.config;
        let expected = if selected == "larp" { "larp" } else { "vodka" };
        assert_eq!(config.core, expected);
        assert_eq!(config.profiles, c.profiles);
        assert!(!config.plugins.contains_key("bogdymenu"));
        assert_eq!(config.plugins.get("kerosene"), Some(&false));
        assert_eq!(session.host.cores().len(), 3);
        let bootstrap = serde_json::to_value(session.bootstrap()?)?;
        let previous = bootstrap["previousSaves"].as_array().unwrap();
        assert_eq!(previous.len(), usize::from(selected != expected));
        assert_eq!(fs::read(&file)?, old_config);
        assert_eq!(fs::read(&external)?, old_external);
        let plan = engine::prepare(&session.host, config)?;
        assert_eq!(plan.base, expected);
        assert_eq!(env(&plan.cmd, "LARP_RESOLUTION"), None);
        let target = sessions.join(expected).join("data").join(files::TITLE);
        let ini = fs::read_to_string(target.join("settings.ini"))?;
        for key in [
            "frame_rate",
            "resolution",
            "ultrawide",
            "hdr",
            "pad_a",
            "fps_mode",
        ] {
            assert!(
                !ini.lines()
                    .any(|line| line.starts_with(&format!("{key} =")))
            );
        }
        if selected != expected {
            assert!(!target.join("saves").exists());
            let original = sessions.join(selected).join("data");
            assert_eq!(previous[0], serde_json::to_value(&original)?);
            files::import_saves(&original, &session.path("data")?)?;
            assert_eq!(fs::read_to_string(target.join("saves/player"))?, "progress");
            assert!(files::import_saves(&original, &session.path("data")?).is_err());
            assert_eq!(
                serde_json::to_value(session.bootstrap()?)?["previousSaves"],
                serde_json::json!([])
            );
        }
        assert_eq!(fs::read_to_string(save)?, "progress");
        config.save(&session.host.home)?;
        assert_eq!(Config::load(&session.host.home)?.profiles, c.profiles);
        c.profiles
            .get_mut("默认")
            .unwrap()
            .insert("frame_rate".into(), "bogus".into());
        assert!(c.validate().is_err());
    }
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
            assert!(core.available);
            c.core = core.id.clone();
            engine::exe_hash(&core.path)?;
            for (trainer, addon, file) in [
                ("kerosene", "chaos", "ChaosAddon.asi"),
                ("vicemenu", "garage", "scripts/garage/main.lua"),
            ] {
                c.plugins.clear();
                c.plugins.insert("kerosene".into(), false);
                c.plugins.insert(trainer.into(), true);
                c.plugins.insert(addon.into(), true);
                c.mods = true;
                let plan = engine::prepare(&h, &c)?;
                assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
                assert!(core.instance(&h.home).join("active").join(file).is_file());
                assert_eq!(
                    fs::read_to_string(plan.changes.with_file_name("menu.tsv"))?
                        .lines()
                        .count(),
                    28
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
    let shown = |cmd: &Command| -> Result<String> {
        let menu = fs::read_to_string(env(cmd, "UNIFIED_MENU_FILE").unwrap())?;
        Ok(menu
            .lines()
            .find(|line| line.starts_with("control.shoot_key\t"))
            .unwrap()
            .split('\t')
            .nth(5)
            .unwrap()
            .into())
    };
    assert_eq!(shown(&larp.cmd)?, "Mouse4");
    assert!(
        fs::read_to_string(env(&larp.cmd, "LARP_CONTROLS_INI").unwrap())?
            .lines()
            .any(|l| l == "shoot_key = Mouse4")
    );
    c.core = "vodka".into();
    let vodka = engine::prepare(&h, &c)?;
    assert_eq!(shown(&vodka.cmd)?, "Mouse4, Mouse5");
    assert!(
        fs::read_to_string(env(&vodka.cmd, "LARP_MNK_BINDINGS").unwrap())?
            .contains("RT = Mouse4, Mouse5")
    );
    assert!(model::apply_record(&mut c, "vodka", "control.jump\tkey\tF10").is_err());
    c.core = "larp".into();
    let change = |c: &mut Config, key: &str| {
        model::apply_record(c, "larp", &format!("control.shoot_key\tkey\t{key}"))
    };
    assert!(!change(&mut c, "Mouse4")?);
    assert!(change(&mut c, "Mouse1")?);
    assert_eq!(c.values()["control.shoot_key"], "Mouse1, Mouse5");
    assert!(change(&mut c, "Mouse5")?);
    assert_eq!(c.values()["control.shoot_key"], "Mouse5");
    assert!(change(&mut c, "")?);
    assert_eq!(shown(&engine::prepare(&h, &c)?.cmd)?, "未绑定");
    Ok(())
}
