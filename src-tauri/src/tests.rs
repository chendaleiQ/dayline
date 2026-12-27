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
    let darner = bin.join("cores/darner/darner.exe");
    fs::create_dir_all(darner.parent().unwrap())?;
    fs::write(darner, "MZ")?;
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
    c.profiles
        .get_mut("默认")
        .unwrap()
        .insert("first_person".into(), "on".into());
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
        if id == "larp" {
            assert_eq!(env(cmd, "LARP_FIRST_PERSON").as_deref(), Some("on"));
            assert!(!settings.contains("first_person_"));
        } else {
            assert!(settings.contains("first_person = on"));
        }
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
        assert_eq!(menu.lines().count(), 23);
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
        let native = fs::read_to_string(
            PathBuf::from(env(cmd, "UNIFIED_MENU_FILE").unwrap()).with_file_name("native.tsv"),
        )?;
        for name in ["sensitivity", "invert_y"] {
            assert!(
                native
                    .lines()
                    .any(|l| l.starts_with(&format!("{name}\t$control\tdefault\t")))
            );
        }
        assert!(native.contains(if id == "larp" {
            "first_person\t$control\t"
        } else {
            "first_person\tfirst_person\t"
        }));
        assert!(native.contains(if id == "larp" {
            "display_mode\t$control\t"
        } else {
            "display_mode\tdisplay_mode\t"
        }));
        assert!(
            !native
                .lines()
                .any(|line| line.split('\t').nth(1) == Some("-"))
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
        "vicemenu/ViceLua.asi",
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
    assert_eq!(
        fs::read_to_string(dir.join("ViceHook.ini"))?,
        "[keys]\nreload_key=Insert\n"
    );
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
        assert_eq!(session.host.cores().len(), 4);
        let bootstrap = serde_json::to_value(session.bootstrap()?)?;
        let previous = bootstrap["previousSaves"].as_array().unwrap();
        assert_eq!(previous.len(), usize::from(selected != expected));
        assert_eq!(fs::read(&file)?, old_config);
        assert_eq!(fs::read(&external)?, old_external);
        let plan = engine::prepare(&session.host, config)?;
        assert_eq!(plan.base, expected);
        assert_eq!(
            env(&plan.cmd, "LARP_RESOLUTION").as_deref(),
            (expected == "vodka").then_some("3840x1600")
        );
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
            assert_eq!(
                fs::read_to_string(
                    session
                        .path("data")?
                        .join(files::TITLE)
                        .join("saves/player")
                )?,
                "progress"
            );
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
                if core.prebuilt {
                    assert_eq!(plan.skipped, vec!["跳跃 / 攀爬"]);
                } else {
                    assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
                }
                assert!(core.instance(&h.home).join("active").join(file).is_file());
                if let Some(changes) = &plan.changes {
                    assert_eq!(
                        fs::read_to_string(changes.with_file_name("menu.tsv"))?
                            .lines()
                            .count(),
                        23
                    );
                }
                engine::exe_hash(&core.instance(&h.home).join("active/ViceHook.dll"))?;
                assert_eq!(
                    core.instance(&h.home).join("active/ViceLua.asi").is_file(),
                    trainer == "vicemenu"
                );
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

#[test]
fn offline_uses_selected_gpu_cache_without_loading_mods_or_touching_saves() -> Result<()> {
    for amd in [false, true] {
        let temp = tempfile::tempdir()?;
        let host = host(temp.path(), amd)?;
        let mut config = config(temp.path())?;
        let shared = host.root.join("cores/common");
        for file in ["fsr/amd_fidelityfx_loader_dx12.dll", "xess/libxess.dll"] {
            let dst = shared.join(file);
            fs::create_dir_all(dst.parent().unwrap())?;
            fs::write(dst, b"new")?;
        }
        for core in host.cores() {
            config.core = core.id.clone();
            if !core.precompilable() {
                assert!(engine::command(&host, &config, Some(engine::Preparation::Shaders)).is_err());
                continue;
            }
            let key = if core.id == "kovak" { "KOVAK" } else { "LARP" };
            let before = core
                .data(&host.home)
                .join(files::TITLE)
                .join("settings.ini");
            fs::create_dir_all(before.parent().unwrap())?;
            fs::write(&before, "existing ini")?;
            let old = core.path.parent().unwrap().join("fsr");
            fs::create_dir_all(&old)?;
            fs::write(old.join("amd_fidelityfx_loader_dx12.dll"), b"old")?;
            for pass in [engine::Preparation::Shaders, engine::Preparation::Pipelines] {
                let offline = engine::command(&host, &config, Some(pass))?;
                let cmd = &offline.cmd;
                let args = cmd.get_args().collect::<Vec<_>>();
                assert_eq!(cmd.get_program(), core.path);
                assert_eq!(
                    args[0],
                    if pass == engine::Preparation::Shaders {
                        "prepare-shaders"
                    } else {
                        "dayline-pipelines"
                    }
                );
                let extra = if pass == engine::Preparation::Shaders {
                    assert_eq!(args[1], config.game_dir);
                    assert_eq!(args[2..4], ["--prepare-mode", "full"]);
                    &args[4..]
                } else {
                    &args[1..]
                };
                if core.id == "vodka" {
                    assert_eq!(extra, ["--console", "series-s"]);
                } else {
                    assert!(extra.is_empty());
                }
                assert_eq!(env(cmd, &format!("{key}_NO_MODS")).as_deref(), Some("1"));
                assert!(env(cmd, "UNIFIED_MENU_FILE").is_none());
                assert!(env(cmd, "UNIFIED_SAVES_DIR").is_none());
                assert!(env(cmd, &format!("{key}_TRAINER")).is_none());
                let cache = PathBuf::from(env(cmd, &format!("{key}_CACHE_DIR")).unwrap());
                assert_eq!(
                    cache,
                    core.instance(&host.home)
                        .join(if amd { "cache-amd" } else { "cache" })
                );
                assert_eq!(fs::read_to_string(&before)?, "existing ini");
                assert_eq!(
                    PathBuf::from(env(cmd, &format!("{key}_FSR_PATH")).unwrap()),
                    shared.join("fsr")
                );
                assert_eq!(
                    env(cmd, &format!("{key}_XESS_PATH")).is_some(),
                    core.id != "larp"
                );
            }
            let live = engine::prepare(&host, &config)?;
            assert_eq!(live.cmd.get_args().next().unwrap(), "run");
            assert_eq!(
                PathBuf::from(env(&live.cmd, &format!("{key}_FSR_PATH")).unwrap()),
                shared.join("fsr")
            );
        }
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn offline_queue_handles_split_output_missing_history_failure_and_cancel() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};
    let temp = tempfile::tempdir()?;
    let host = host(temp.path(), true)?;
    let mut cfg = config(temp.path())?;
    cfg.core = "larp".into();
    cfg.save(&host.home)?;
    let sentinel = host.home.join("order");
    for core in host.cores().into_iter().filter(|c| c.precompilable()) {
        let script = format!(
            r#"#!/bin/sh
echo '{} '"$1" >> '{}'
case "$1" in
 prepare-shaders)
   printf 'containers   scanning for shaders (files scanned: 7, unique shaders: 5, processed: 3)\nPROG'
   sleep .03
   printf 'RESS 4/5\nprepared     5/5 shaders (4 cached, 1 newly translated, 3 pipelines, 0 skipped)\n'
   ;;
 dayline-pipelines)
   case '{}' in
     vodka) echo DAYLINE_NO_HISTORY ;;
     larp) echo DAYLINE_PSO 8/10; echo DAYLINE_DRAINED 10 4 2 4 0 ;;
     kovak) exit 3 ;;
   esac ;;
 *) exit 9 ;;
esac
"#,
            core.name,
            sentinel.display(),
            core.id
        );
        fs::write(&core.path, script)?;
        fs::set_permissions(&core.path, fs::Permissions::from_mode(0o755))?;
    }
    let mut s = Session::new(host)?;
    s.downloading = true;
    assert!(s.start_precompile(true).is_err());
    s.downloading = false;
    let first = serde_json::to_value(s.start_precompile(true)?)?;
    assert_eq!(first["precompile"]["total"], 3);
    assert!(s.idle().is_err());
    assert!(s.save(cfg.clone()).is_err());
    assert!(s.play(cfg.clone()).is_err());
    assert!(s.start_precompile(false).is_err());
    assert!(!s.running());
    let drain = |s: &mut Session| -> Result<()> {
        let start = Instant::now();
        while s.compiling() {
            assert!(start.elapsed() < Duration::from_secs(6));
            s.poll()?;
            std::thread::sleep(Duration::from_millis(8));
        }
        s.idle()
    };
    drain(&mut s)?;
    let status = serde_json::to_value(s.status())?;
    assert_eq!(status["precompile"]["stage"], "预编译结束，有未完成项目");
    let lines = status["precompile"]["results"].as_array().unwrap();
    assert_eq!(lines.len(), 3);
    for (line, text) in lines.iter().zip([
        "暂无历史管线",
        "新建 4，复用 6",
        "着色器 5/5，历史管线未完成",
    ]) {
        assert!(line.as_str().unwrap().contains(text), "{line}");
    }
    assert_eq!(fs::read_to_string(&sentinel)?.lines().count(), 6);
    assert_eq!(s.config.core, "larp");
    assert_eq!(Config::load(&s.host.home)?.core, "larp");

    // Reuse the same executable for each run. Warnings and source names
    // belong to a single core, not the whole queue or subsequent runs.
    let run = |s: &mut Session, all: bool, shaders: &str, pipelines: &str| -> Result<_> {
        for core in s.host.cores().into_iter().filter(|c| c.precompilable()) {
            let output = if all && core.id != "larp" {
                "DAYLINE_NO_HISTORY"
            } else {
                pipelines
            };
            fs::write(
                &core.path,
                format!(
                    "#!/bin/sh\ncase \"$1\" in\nprepare-shaders) echo '{shaders}' ;;\ndayline-pipelines) echo '{output}' ;;\nesac\n"
                ),
            )?;
        }
        s.start_precompile(all)?;
        drain(s)?;
        let status = serde_json::to_value(s.status())?;
        Ok(status["precompile"].clone())
    };
    let prepared = "prepared 5/5 shaders (0 skipped, 0 unreadable inputs)";
    let drained = "DAYLINE_DRAINED 10 4 2 4 0";
    let partial = "预编译结束，有未完成项目";
    let seeded = format!("DAYLINE_SEED vodka\n{drained}");
    let task = run(&mut s, true, prepared, &seeded)?;
    assert_eq!(task["stage"], "部分核心暂无管线记录");
    assert!(
        task["results"][1]
            .as_str()
            .unwrap()
            .contains("采用本机 VODKA 记录")
    );
    assert!(!task["results"][2].as_str().unwrap().contains("采用本机"));
    let task = run(&mut s, true, prepared, "DAYLINE_NO_HISTORY")?;
    assert_eq!(task["stage"], "仅完成着色器预编译");
    let task = run(
        &mut s,
        false,
        prepared,
        &format!("DAYLINE_CACHE_WARN\n{drained}"),
    )?;
    assert_eq!(task["stage"], partial);
    assert!(
        task["results"][0]
            .as_str()
            .unwrap()
            .contains("缓存未完整保存")
    );
    for shaders in [
        "prepared 4/5 shaders (1 skipped)",
        "prepared 5/5 shaders (0 skipped, 1 unreadable inputs)",
        "Shader preparation: 1 pipeline checks deferred after an interrupted run.\nprepared 5/5 shaders",
        "Shader preparation: 1 mesh pipeline checks unsupported on this device.\nprepared 5/5 shaders",
        "Shader preparation: 1 pipeline checks failed.\nprepared 5/5 shaders",
    ] {
        assert_eq!(
            run(&mut s, false, shaders, drained)?["stage"],
            partial,
            "{shaders}"
        );
    }
    for output in ["DAYLINE_DRAINED 10 4 2 3 0", "DAYLINE_DRAINED 10 4 2 4 1"] {
        assert_eq!(
            run(&mut s, false, prepared, output)?["stage"],
            partial,
            "{output}"
        );
    }
    assert_eq!(
        run(&mut s, false, prepared, drained)?["stage"],
        "本机已知管线预编译完成"
    );

    fs::write(s.host.core(&cfg)?.path, "#!/bin/sh\nexec sleep 20\n")?;
    let first = serde_json::to_value(s.start_precompile(false)?)?;
    assert_eq!(first["precompile"]["total"], 1);
    s.cancel_precompile()?;
    drain(&mut s)?;
    let status = serde_json::to_value(s.status())?;
    assert_eq!(status["precompile"]["stage"], "已取消预编译");
    Ok(())
}

fn old_slot(host: &Host, id: &str, bytes: &[u8]) -> Result<PathBuf> {
    let data = host.home.join("sessions").join(id).join("data");
    let saves = data.join(files::TITLE).join("saves");
    let version = files::folder(&saves.join("0009000000000001/SCID/slot/v1"))?;
    if !bytes.is_empty() {
        fs::write(version.join("manifest"), bytes)?;
        fs::File::options()
            .write(true)
            .open(version.join("manifest"))?
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1700000000))?;
    }
    Ok(data)
}

#[test]
fn all_builtins_use_one_live_save_tree_and_preserve_old_slots() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let h = host(dir.path(), false)?;
    let mut c = config(dir.path())?;
    c.save(&h.home)?;
    let old = old_slot(&h, "vodka", b"old")?;
    old_slot(&h, "kovak", b"old")?;
    old_slot(&h, "larp", b"")?;
    let slot = Path::new("0009000000000001/SCID/slot/v1/manifest");
    let shared = h.home.join("shared/data");
    let saves = shared.join(files::TITLE).join("saves");
    files::folder(&saves.join("empty-provider/user"))?;
    let s = Session::new(h)?;
    let boot = serde_json::to_value(s.bootstrap()?)?;
    assert_eq!(boot["sharedSaves"], true);
    assert_eq!(boot["hasSaves"], true);
    assert_eq!(boot["saveChoices"], serde_json::json!([]));
    assert!(boot["migratedFrom"].as_str().unwrap().contains(" / "));
    assert_eq!(s.path("data")?, shared);
    assert_eq!(s.path("backups")?, s.host.home.join("backups/shared"));
    let private_slot = old.join(files::TITLE).join("saves").join(slot);
    assert_eq!(
        fs::metadata(&private_slot)?.modified()?,
        fs::metadata(saves.join(slot))?.modified()?
    );
    let mut previous = "old";
    for id in ["larp", "kovak", "vodka", "larp"] {
        c.core = id.into();
        let plan = engine::prepare(&s.host, &c)?;
        let selected = PathBuf::from(env(&plan.cmd, "UNIFIED_SAVES_DIR").unwrap());
        assert_eq!(selected, saves);
        assert_eq!(fs::read_to_string(selected.join(slot))?, previous);
        fs::write(selected.join(slot), id)?;
        previous = id;
    }
    assert_eq!(fs::read(private_slot)?, b"old");
    let backup = files::backup(&shared, &s.path("backups")?)?;
    assert_eq!(
        fs::read(backup.join(files::TITLE).join("saves").join(slot))?,
        b"larp"
    );
    fs::remove_file(saves.join(slot))?;
    assert_eq!(serde_json::to_value(s.bootstrap()?)?["hasSaves"], false);
    Ok(())
}

#[test]
fn different_histories_require_explicit_choice_and_exclusive_access() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut h = host(dir.path(), true)?;
    let c = config(dir.path())?;
    let core = h.core(&c)?;
    let from = old_slot(&h, "larp", b"one")?;
    let other = old_slot(&h, "kovak", b"two")?;
    let shared = crate::saves::data(&h.home, &core);
    let slot = Path::new("7952987A/saves/0009000000000001/SCID/slot/v1/manifest");
    let choices = crate::saves::state(&h, &core, false)?;
    assert_eq!(choices.save_choices.len(), 2);
    assert!(engine::prepare(&h, &c).is_err());
    assert!(crate::saves::source(&h, &core, "../larp", true).is_err());
    assert_eq!(crate::saves::source(&h, &core, "larp", false)?, from);
    assert!(!shared.join(slot).exists());
    {
        let _guard = crate::saves::lock(&shared)?;
        assert!(crate::saves::source(&h, &core, "larp", true).is_err());
        assert!(engine::prepare(&h, &c).is_err());
    }
    crate::saves::source(&h, &core, "larp", true)?;
    assert!(crate::saves::source(&h, &core, "kovak", true).is_err());
    assert_eq!(fs::read(shared.join(slot))?, b"one");
    assert_eq!(fs::read(from.join(slot))?, b"one");
    assert_eq!(fs::read(other.join(slot))?, b"two");
    {
        let _guard = crate::saves::lock(&shared)?;
        assert!(engine::prepare(&h, &c).is_err());
    }
    h.extra.push(engine::External {
        path: core.path,
        sha: "a".repeat(64),
        base: "larp".into(),
        managed_mods: false,
    });
    let external = h.cores().pop().unwrap();
    assert!(external.expected.is_some());
    assert_eq!(
        crate::saves::data(&h.home, &external),
        external.data(&h.home)
    );
    assert!(crate::saves::source(&h, &external, "larp", true).is_err());
    Ok(())
}

#[test]
fn preparation_identifies_live_mod_flags_without_loading_plugins() -> Result<()> {
    for mode in ["off", "kr", "on"] {
        let temp = tempfile::tempdir()?;
        let h = host(temp.path(), false)?;
        let mut c = config(temp.path())?;
        c.theme = "light".into();
        c.mods = mode != "off";
        c.plugins.insert("kerosene".into(), mode == "kr");
        c.plugins.insert("vicemenu".into(), mode == "on");
        for file in [
            "kerosene/larp/Kerosene.asi",
            "kerosene/larp/ViceHook.dll",
            "vicemenu/ViceHook.dll",
            "vicemenu/ViceMenu.asi",
            "vicemenu/ViceLua.asi",
        ] {
            let path = h.root.join("plugins").join(file);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, file)?;
        }
        for core in h.cores().into_iter().filter(|c| c.precompilable()) {
            c.core.clone_from(&core.id);
            let offline = engine::command(&h, &c, Some(engine::Preparation::Pipelines))?.cmd;
            let prefix = if core.id == "kovak" { "KOVAK" } else { "LARP" };
            assert!(!core.instance(&h.home).join("active").exists());
            assert_eq!(env(&offline, "UNIFIED_PSO_MODS").as_deref(), Some(mode));
            assert!(env(&offline, &format!("{prefix}_MODS_DIR")).is_none());
            assert_eq!(
                env(&offline, &format!("{prefix}_NO_MODS")).as_deref(),
                Some("1")
            );
            let live = engine::prepare(&h, &c)?.cmd;
            assert_eq!(
                env(&live, &format!("{prefix}_MODS_DIR")),
                env(&offline, "UNIFIED_PSO_MODS_DIR")
            );
            assert_eq!(
                env(&live, &format!("{prefix}_NO_MODS")).is_some(),
                mode == "off"
            );
            assert_eq!(
                env(&live, &format!("{prefix}_TRAINER")).is_some(),
                mode == "kr"
            );
            assert_eq!(
                env(&live, "LARP_OVERLAY_THEME"),
                env(&offline, "LARP_OVERLAY_THEME")
            );
            assert!(env(&live, "UNIFIED_PSO_MODS").is_none());
        }
    }
    Ok(())
}

#[test]
fn only_offline_pipeline_pass_borrows_local_recipes() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let h = host(tmp.path(), false)?;
    let mut c = config(tmp.path())?;
    let source = h.core(&c)?.instance(&h.home).join("cache/pipelines");
    fs::create_dir_all(&source)?;
    for (file, data) in [
        ("created-pipelines.bin", b"VICPSOS1"),
        ("created-shaders.bin", b"VICPSHD1"),
    ] {
        fs::write(
            source.join(file),
            [data.as_slice(), &[1, 0, 0, 0, 9]].concat(),
        )?;
    }
    c.core = "larp".into();
    let replay = engine::command(&h, &c, Some(engine::Preparation::Pipelines))?.cmd;
    assert_eq!(
        env(&replay, "UNIFIED_PSO_SEED_NAME").as_deref(),
        Some("vodka")
    );
    assert_eq!(
        PathBuf::from(env(&replay, "UNIFIED_PSO_SEED").unwrap()),
        source
    );
    assert_eq!(
        PathBuf::from(env(&replay, "LARP_CACHE_DIR").unwrap()),
        h.core(&c)?.instance(&h.home).join("cache")
    );
    for pass in [None, Some(engine::Preparation::Shaders)] {
        let cmd = engine::command(&h, &c, pass)?.cmd;
        assert!(env(&cmd, "UNIFIED_PSO_SEED").is_none());
    }
    Ok(())
}

#[test]
fn legacy_shortcuts_keep_usable_secondary_keys_across_profiles() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut c = config(tmp.path())?;
    let profile = c.profiles.get_mut("默认").unwrap();
    profile.insert("control.jump".into(), "F9, J".into());
    profile.insert("control.aim_key".into(), "0xDb".into());
    c.profiles.insert("二".into(), c.values().clone());
    model::store(&tmp.path().join("config.json"), &c)?;
    let mut fixed = Config::load(tmp.path())?;
    for profile in fixed.profiles.values() {
        assert_eq!(profile["control.jump"], "J");
        assert_eq!(
            profile["control.aim_key"],
            model::catalog()
                .iter()
                .find(|item| item.id == "control.aim_key")
                .unwrap()
                .default
        );
    }
    for key in [
        "F5", "f6", "F7", "0x77", "0x78", "F9", "F10", "0xDB", "0xdd",
    ] {
        assert!(
            model::apply_record(&mut fixed, "larp", &format!("control.jump\tkey\t{key}")).is_err()
        );
    }
    Ok(())
}

fn fake_x64_exe(marker: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0u8; 256];
    bytes[0..2].copy_from_slice(b"MZ");
    bytes[60..64].copy_from_slice(&128u32.to_le_bytes());
    bytes[128..134].copy_from_slice(b"PE\0\0\x64\x86");
    bytes.extend_from_slice(marker);
    bytes
}

#[test]
fn darner_stages_runtime_maps_settings_and_supports_local_import() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut h = host(temp.path(), true)?;
    let shared = h.root.join("cores/common");
    for file in [
        "fsr/amd_fidelityfx_loader_dx12.dll",
        "xess/libxess_fg.dll",
    ] {
        let dst = shared.join(file);
        fs::create_dir_all(dst.parent().unwrap())?;
        fs::write(dst, b"dll")?;
    }
    let darner_dir = h.root.join("cores/darner");
    fs::write(darner_dir.join("vcruntime140.dll"), b"crt")?;
    let mut c = config(temp.path())?;
    c.core = "darner".into();
    c.profiles
        .get_mut("默认")
        .unwrap()
        .insert("draw_scale".into(), "80%".into());
    c.profiles
        .get_mut("默认")
        .unwrap()
        .insert("dlss_preset".into(), "M".into());

    let plan = engine::prepare(&h, &c)?;
    let cmd = &plan.cmd;
    assert_eq!(plan.base, "darner");
    assert!(plan.changes.is_none());
    let staged = h.home.join("sessions/darner/runtime/darner.exe");
    assert_eq!(cmd.get_program(), staged);
    assert!(staged.is_file());
    assert!(h.home.join("sessions/darner/runtime/vcruntime140.dll").is_file());
    assert_eq!(
        plan.native_exe.as_deref(),
        Some(h.home.join("sessions/darner/runtime/native/darner.exe").as_path())
    );
    assert_eq!(
        PathBuf::from(env(cmd, "DARNER_DATA_DIR").unwrap()),
        h.home.join("sessions/darner/data")
    );
    assert_eq!(
        PathBuf::from(env(cmd, "DARNER_HOME").unwrap()),
        h.home.join("sessions/darner")
    );
    assert_eq!(env(cmd, "DARNER_LANGUAGE").as_deref(), Some("zh-CN"));
    assert_eq!(
        PathBuf::from(env(cmd, "DARNER_FSR_PATH").unwrap()),
        shared.join("fsr")
    );
    assert_eq!(
        PathBuf::from(env(cmd, "DARNER_XESS_PATH").unwrap()),
        shared.join("xess")
    );
    assert!(env(cmd, "DARNER_SHADER_REPLACE").is_none());
    assert!(env(cmd, "UNIFIED_MENU_FILE").is_none());
    assert!(env(cmd, "UNIFIED_SAVES_DIR").is_none());
    assert!(env(cmd, "LARP_OVERLAY_THEME").is_none());
    let title = h.home.join("sessions/darner/data").join(files::TITLE);
    let settings = fs::read_to_string(title.join("settings.ini"))?;
    assert!(settings.starts_with("[picture]"));
    assert!(settings.contains("resolution = 1920x1080"));
    assert!(settings.contains("frame_rate = 60"));
    assert!(settings.contains("draw_distance = 80%"));
    assert!(settings.contains("dlss_preset = m"));
    assert!(!title.join("controls.ini").exists());
    assert!(!title.join("bindings.ini").exists());
    let args: Vec<String> = cmd
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        args,
        vec![
            "run".to_owned(),
            c.game_dir.join("game_scarlett_master.exe").to_string_lossy().into_owned(),
            "--console".to_owned(),
            "series-s".to_owned(),
        ]
    );
    assert!(engine::command(&h, &c, Some(engine::Preparation::Shaders)).is_err());

    // Local darner.exe import launches in place and supports managed mods.
    let local_dir = files::folder(&temp.path().join("local-darner"))?;
    let local_exe = local_dir.join("darner.exe");
    fs::write(&local_exe, fake_x64_exe(b"DARNER_DATA_DIR"))?;
    h.import(&local_exe)?;
    let imported = h.cores().into_iter().find(|core| core.expected.is_some()).unwrap();
    assert_eq!(imported.base, "darner");
    assert!(imported.prebuilt);
    assert!(imported.managed_mods);
    c.core = imported.id.clone();
    let local_plan = engine::prepare(&h, &c)?;
    assert_eq!(local_plan.cmd.get_program(), local_exe.canonicalize()?);
    assert_eq!(
        local_plan.native_exe.as_deref(),
        Some(local_exe.canonicalize()?.parent().unwrap().join("native/darner.exe").as_path())
    );

    // Bootstrap reports independent saves and suggests shared saves when Darner has none.
    let shared_slot = h.home.join("shared/data").join(files::TITLE).join("saves/slot/manifest");
    fs::create_dir_all(shared_slot.parent().unwrap())?;
    fs::write(&shared_slot, b"progress")?;
    c.core = "darner".into();
    c.save(&h.home)?;
    let session = Session::new(h)?;
    let boot = serde_json::to_value(session.bootstrap()?)?;
    assert_eq!(boot["sharedSaves"], false);
    assert!(
        boot["previousSaves"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| PathBuf::from(v.as_str().unwrap()) == session.host.home.join("shared/data"))
    );
    Ok(())
}
