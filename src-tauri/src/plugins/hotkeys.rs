//! A trainer key must reach the ASI, not trigger ViceHook before it sees it.
//! Each trainer has its own INI parser and its own names for the same keys.
use super::*;
use crate::model::write;

// Consume requests left by 0.1.3 when KR is next restored from plugin-data.
const RESET: &str = "restore-kerosene-f4";

pub(crate) fn binding<'a>(trainer: &str, key: &'a str) -> Result<&'a str> {
    match (trainer, key) {
        ("kerosene" | "vicemenu", "F4")
        | ("kerosene", "End" | "Pause")
        | ("vicemenu", "F1" | "F3" | "F12") => Ok(key),
        ("kerosene", "PageUp") => Ok("Page Up"),
        ("kerosene", "PageDown") => Ok("Page Down"),
        ("kerosene", "ScrollLock") => Ok("Scroll Lock"),
        ("vicemenu", "PageUp") => Ok("PRIOR"),
        ("vicemenu", "PageDown") => Ok("NEXT"),
        _ => anyhow::bail!("不支持该修改器菜单键"),
    }
}

fn read(path: &Path) -> Result<String> {
    if !path.try_exists()? {
        return Ok(String::new());
    }
    let meta = plain(path)?;
    ensure!(
        meta.is_file() && meta.len() <= 4 << 20,
        "修改器配置文件异常"
    );
    fs::read_to_string(path).context("无法读取修改器快捷键")
}

fn vk(value: &str) -> Option<u8> {
    let value = value.trim().trim_matches(['\'', '"']).to_ascii_uppercase();
    Some(match value.as_str() {
        "PRIOR" | "PAGEUP" | "PAGE UP" => 0x21,
        "NEXT" | "PAGEDOWN" | "PAGE DOWN" => 0x22,
        "END" => 0x23,
        "PAUSE" => 0x13,
        "SCROLL LOCK" | "SCROLLLOCK" => 0x91,
        _ if value.starts_with("0X") => u8::from_str_radix(&value[2..], 16).ok()?,
        _ => value
            .strip_prefix('F')?
            .parse::<u8>()
            .ok()?
            .checked_add(0x6f)?,
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Ini {
    Loader,
    Kr,
    Vice,
}

fn conflict(ini: Ini, section: &str, name: &str, value: &str, pressed: u8) -> bool {
    match ini {
        Ini::Kr if name.starts_with("keybind.") => {
            let key = value.split('|').next().unwrap_or("");
            vk(key.rsplit('+').next().unwrap_or("")) == Some(pressed)
        }
        Ini::Kr => {
            matches!(
                name,
                "clean_key"
                    | "ghost_key"
                    | "noclip_key"
                    | "first_person_key"
                    | "waypoint_key"
                    | "undo_teleport_key"
                    | "auto_drive_key"
                    | "vehicle_jump_key"
                    | "restore_character_key"
                    | "spooner_key"
                    | "search_key"
                    | "favorites_key"
                    | "favorite_row_key"
            ) && vk(value) == Some(pressed)
        }
        Ini::Vice if section == "keys" => {
            let action = name.trim_end_matches('2').to_ascii_lowercase();
            matches!(
                action.as_str(),
                "up" | "down" | "left" | "right" | "select" | "back" | "favourite" | "hotkey"
            ) && vk(value) == Some(pressed)
        }
        Ini::Vice if section == "hotkeys" => {
            // A plain key conflicts even for an on-foot/vehicle-only hotkey.
            vk(name.split_whitespace().next().unwrap_or("")) == Some(pressed)
        }
        _ => false,
    }
}

// KR uses flat, case-sensitive assignments. ViceMenu looks for a case-sensitive
// section and case-insensitive names. ViceHook uses Windows profile APIs.
fn edit(text: &str, ini: Ini, key: &str, reset: bool) -> Result<String> {
    let pressed = vk(key).context("无法识别修改器菜单键")?;
    let lines = text.trim_start_matches('\u{feff}');
    let newline = if lines.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = String::new();
    let mut section = "";
    let mut section_end = None;
    let mut found = false;
    for line in lines.split_inclusive('\n') {
        let trimmed = line.trim();
        if let Some(header) = trimmed.strip_prefix('[') {
            section = match ini {
                Ini::Loader => header.split(']').next().unwrap_or("").trim(),
                _ => header.strip_suffix(']').unwrap_or("").trim(),
            };
        }
        let keys = match ini {
            Ini::Loader => section.eq_ignore_ascii_case("keys"),
            Ini::Kr => true,
            Ini::Vice => section == "keys",
        };
        let mut replacement = None;
        if !trimmed.starts_with([';', '#', '['])
            && let Some((name, raw)) = trimmed.split_once('=')
        {
            let name = name.trim();
            let value = raw.split([';', '#']).next().unwrap().trim();
            ensure!(
                !conflict(ini, section, name, value, pressed),
                "菜单键 {key} 与修改器的 {name} 冲突，请在模组管理中改用其他按键"
            );
            if keys {
                match ini {
                    Ini::Loader if name.eq_ignore_ascii_case("reload_key") => {
                        found = true;
                        if reset || vk(value) == Some(pressed) {
                            replacement = Some("Insert");
                        }
                    }
                    Ini::Loader
                        if name.eq_ignore_ascii_case("console_key")
                            && vk(value) == Some(pressed) =>
                    {
                        replacement = Some("none");
                    }
                    Ini::Kr if name.trim_start_matches("Kerosene settings") == "menu_key" => {
                        found = true;
                        replacement = Some(key);
                    }
                    Ini::Vice if name.eq_ignore_ascii_case("open") => {
                        found = true;
                        replacement = Some(key);
                    }
                    _ => {}
                }
            }
        }
        if let Some(new) = replacement {
            // Neither trainer strips inline comments. Keep the comment on a
            // separate line so the value is a key the trainer actually reads.
            let (prefix, tail) = line.split_once('=').unwrap();
            if let Some(start) = tail.find([';', '#']) {
                out.push_str(tail[start..].trim_end());
                out.push_str(newline);
            }
            out.push_str(prefix);
            out.push('=');
            out.push_str(new);
            if line.ends_with('\n') {
                out.push_str(newline);
            }
        } else {
            out.push_str(line);
        }
        if keys {
            section_end = Some(out.len());
        }
    }
    let add = match ini {
        Ini::Loader if reset || text.is_empty() => Some("reload_key=Insert".to_string()),
        // KR reads its language from settings.ini. Seed only a fresh profile.
        Ini::Kr if lines.trim().is_empty() => {
            Some(format!("menu_key={key}{newline}language=zh-CN"))
        }
        Ini::Kr => Some(format!("menu_key={key}")),
        // ViceMenu already uses F4 if open is absent.
        Ini::Vice if key != "F4" => Some(format!("open={key}")),
        _ => None,
    };
    if !found && let Some(entry) = add {
        let pos = section_end.unwrap_or(out.len());
        let mut addition = String::new();
        if pos > 0 && !out[..pos].ends_with('\n') {
            addition.push_str(newline);
        }
        if ini != Ini::Kr && section_end.is_none() {
            addition.push_str("[keys]");
            addition.push_str(newline);
        }
        addition.push_str(&entry);
        addition.push_str(newline);
        out.insert_str(pos, &addition);
    }
    Ok(out)
}

pub(super) fn apply(instance: &Path, active: &Path, trainer: &str, choice: &str) -> Result<()> {
    let key = binding(trainer, choice)?;
    let marker = instance.join(RESET);
    let reset = trainer == "kerosene" && marker.try_exists()?;
    let menu = if trainer == "kerosene" {
        (
            folder(&active.join("Kerosene"))?.join("settings.ini"),
            Ini::Kr,
            "Kerosene",
        )
    } else {
        (active.join("ViceMenu.ini"), Ini::Vice, "ViceMenu")
    };
    // Check for conflicting user bindings before touching the loader.
    for (path, ini, name) in [menu, (active.join("ViceHook.ini"), Ini::Loader, "ViceHook")] {
        let old = read(&path)?;
        let new = edit(&old, ini, key, reset)?;
        replace(instance, &path, name, &old, &new)?;
    }
    if reset {
        fs::remove_file(marker)?;
    }
    Ok(())
}

fn replace(instance: &Path, path: &Path, name: &str, old: &str, new: &str) -> Result<()> {
    if new == old {
        return Ok(());
    }
    if !old.is_empty() {
        let folder = folder(&instance.join("plugin-data"))?;
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("ini");
        let backup = folder.join(format!("{name}-before-key-{}.{extension}", files::stamp()));
        ensure!(!backup.try_exists()?, "已有同名快捷键备份");
        write(&backup, old.as_bytes())?;
    }
    write(path, new.as_bytes())
}

// Garage 1.2 looks up settings.hotkey via vh.settings. garage.txt contains
// vehicles and a legacy fallback value. Never rewrite the vehicle file.
pub(super) fn garage(instance: &Path, active: &Path, key: &str, menu: &str) -> Result<()> {
    let dir = active.join("scripts/garage");
    plain(&active.join("scripts"))?;
    plain(&dir)?;
    let path = dir.join("store.json");
    if key.is_empty() {
        // Leave both the in-game preference and the Lua host's own recovery
        // for malformed stores intact when the player hasn't opted in.
        if menu == "F12" {
            let store =
                serde_json::from_str::<serde_json::Value>(&read(&path)?).unwrap_or_default();
            let legacy = read(&dir.join("garage.txt"))?;
            let chosen = store["settings"]["hotkey"]
                .as_str()
                .or_else(|| legacy.lines().rev().find_map(|l| l.strip_prefix("hotkey=")));
            ensure!(
                !chosen.is_some_and(|k| k.eq_ignore_ascii_case(menu)),
                "车库召车键已用 F12，请在模组管理中换一个按键"
            );
        }
        return Ok(());
    }
    ensure!(menu != key, "召车键与 ViceMenu 菜单键冲突");
    let old = read(&path)?;
    let mut store = if path.try_exists()? {
        serde_json::from_str::<serde_json::Value>(&old)
            .context("无法读取车库配置，请将召车键改回跟随游戏")?
    } else {
        serde_json::json!({})
    };
    let settings = store
        .as_object_mut()
        .context("车库配置异常，未覆盖")?
        .entry("settings")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .context("车库设置异常，未覆盖")?;
    if settings.get("hotkey").and_then(|v| v.as_str()) == Some(key) {
        return Ok(());
    }
    settings.insert("hotkey".into(), key.into());
    let new = serde_json::to_string(&store)?;
    ensure!(new.len() <= 4 << 20, "车库配置过大，未覆盖");
    replace(instance, &path, "Garage", &old, &new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_configs_default_to_f4_and_new_keys_are_validated() -> Result<()> {
        let mut cfg: Config = serde_json::from_str("{}")?;
        assert!(cfg.trainer_keys.is_empty());
        for (trainer, keys) in [
            (
                "kerosene",
                ["F4", "PageUp", "PageDown", "End", "Pause", "ScrollLock"],
            ),
            ("vicemenu", ["F4", "PageUp", "PageDown", "F1", "F3", "F12"]),
        ] {
            for key in keys {
                cfg.trainer_keys.insert(trainer.into(), key.into());
                cfg.validate()?;
                assert_eq!(serde_json::to_value(&cfg)?["trainerKeys"][trainer], key);
                assert_eq!(vk(binding(trainer, key)?), vk(key));
            }
        }
        for (trainer, key) in [
            ("user:other", "F4"),
            ("kerosene", "F10"),
            ("vicemenu", "Pause"),
            ("kerosene", "F5"),
            ("vicemenu", "F4\nup=F1"),
            ("kerosene", "Insert"),
        ] {
            let mut invalid = cfg.clone();
            invalid.trainer_keys.insert(trainer.into(), key.into());
            assert!(invalid.validate().is_err());
        }
        Ok(())
    }

    #[test]
    fn exact_plugin_names_and_scopes_preserve_comments_and_settings() -> Result<()> {
        let ini = "\u{feff}[Keys]\r\nreload_key = f4  ; old\r\nconsole_key=F8\r\n[debug]\r\nreload_key=F4";
        let fixed =
            "[Keys]\r\n; old\r\nreload_key =Insert\r\nconsole_key=F8\r\n[debug]\r\nreload_key=F4";
        assert_eq!(edit(ini, Ini::Loader, "F4", false)?, fixed);
        assert_eq!(edit(fixed, Ini::Loader, "F4", false)?, fixed);
        assert_eq!(
            edit(
                "[keys]\nconsole_key=0x73\n[debug]\nx=1",
                Ini::Loader,
                "F4",
                true
            )?,
            "[keys]\nconsole_key=none\nreload_key=Insert\n[debug]\nx=1"
        );
        assert_eq!(
            edit(
                "menu_key=Home # old\nmenu_pad=RB+Left\nmenu_key=auto",
                Ini::Kr,
                "Page Up",
                false
            )?,
            "# old\nmenu_key=Page Up\nmenu_pad=RB+Left\nmenu_key=Page Up"
        );
        assert_eq!(
            edit(
                "[menu]\nopen=keep\n[keys]\nOPEN=F4\nopen2=F6\n[favourites]\nitems=Keep",
                Ini::Vice,
                "NEXT",
                false
            )?,
            "[menu]\nopen=keep\n[keys]\nOPEN=NEXT\nopen2=F6\n[favourites]\nitems=Keep"
        );
        assert_eq!(
            edit("[Keys]\nopen=F3", Ini::Vice, "PRIOR", false)?,
            "[Keys]\nopen=F3\n[keys]\nopen=PRIOR\n"
        );
        assert_eq!(
            edit("[keys]\nup=UP\n[menu]\nx=1", Ini::Vice, "F12", false)?,
            "[keys]\nup=UP\nopen=F12\n[menu]\nx=1"
        );
        Ok(())
    }

    #[test]
    fn only_new_kr_profiles_start_in_simplified_chinese() -> Result<()> {
        let fresh = edit("", Ini::Kr, "F4", false)?;
        assert_eq!(fresh, "menu_key=F4\nlanguage=zh-CN\n");
        assert_eq!(edit(&fresh, Ini::Kr, "F4", false)?, fresh);
        assert_eq!(
            edit("language=fr-FR\r\n", Ini::Kr, "Page Down", false)?,
            "language=fr-FR\r\nmenu_key=Page Down\r\n"
        );
        assert_eq!(edit("", Ini::Vice, "F4", false)?, "");
        assert_eq!(
            edit("", Ini::Loader, "F4", false)?,
            "[keys]\nreload_key=Insert\n"
        );
        Ok(())
    }

    #[test]
    fn custom_conflicts_are_not_silently_overwritten() -> Result<()> {
        for (ini, text) in [
            (Ini::Kr, "noclip_key=0x21"),
            (Ini::Kr, "keybind.0=Ctrl+Page Up|none|0|0|Player|Test"),
            (Ini::Vice, "[keys]\nup2=PAGEUP"),
            (Ini::Vice, "[hotkeys]\nPRIOR ON FOOT=God mode"),
        ] {
            assert!(edit(text, ini, "PRIOR", false).is_err());
        }
        let ini = "[hotkeys]\nCTRL+PRIOR=God mode";
        assert!(edit(ini, Ini::Vice, "PRIOR", false)?.contains(ini));
        Ok(())
    }

    #[test]
    fn explicit_reset_keeps_player_settings_and_backs_up_both_files() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let instance = tmp.path();
        let active = folder(&instance.join("active"))?;
        let ini = folder(&active.join("Kerosene"))?.join("settings.ini");
        fs::write(&ini, "menu_key=F12\nlanguage=zh-CN")?;
        let loader = active.join("ViceHook.ini");
        fs::write(&loader, "[keys]\nreload_key=F4\n")?;
        fs::write(instance.join(RESET), "1")?;
        apply(instance, &active, "kerosene", "F4")?;
        apply(instance, &active, "kerosene", "F4")?;
        assert_eq!(fs::read_to_string(ini)?, "menu_key=F4\nlanguage=zh-CN");
        assert_eq!(fs::read_to_string(loader)?, "[keys]\nreload_key=Insert\n");
        assert_eq!(fs::read_dir(instance.join("plugin-data"))?.count(), 2);
        assert!(!instance.join(RESET).exists());
        Ok(())
    }

    #[test]
    fn each_core_uses_the_saved_trainer_key_after_switches() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let home = folder(&root.join("home"))?;
        let kr = folder(&root.join("plugins/kerosene/larp/Kerosene"))?;
        let vice = folder(&root.join("plugins/vicemenu"))?;
        let original = "menu_key=auto\nmenu_pad=RB+Left";
        fs::write(kr.join("settings.ini"), original)?;
        fs::write(kr.parent().unwrap().join("Kerosene.asi"), "KR")?;
        fs::write(kr.parent().unwrap().join("ViceHook.dll"), "loader")?;
        fs::write(vice.join("ViceMenu.asi"), "VM")?;
        fs::write(vice.join("ViceHook.dll"), "loader")?;
        fs::write(vice.join("ViceLua.asi"), "scripts")?;
        let cfg: Config =
            serde_json::from_str(r#"{"trainerKeys":{"kerosene":"PageUp","vicemenu":"PageDown"}}"#)?;
        cfg.save(&home)?;
        for core in ["vodka", "larp", "kovak"] {
            let instance = home.join("sessions").join(core);
            let mut config = Config::load(&home)?;
            let activate = |config: &Config| {
                crate::plugins::activate(root, &home, &instance, config).map(|r| r.0)
            };
            let dir = activate(&config)?;
            let settings = dir.join("Kerosene/settings.ini");
            assert_eq!(
                fs::read_to_string(&settings)?,
                "menu_key=Page Up\nmenu_pad=RB+Left"
            );
            fs::write(dir.join("ViceHook.ini"), "[keys]\nreload_key=0x21\n")?;
            activate(&config)?;
            assert_eq!(
                fs::read_to_string(dir.join("ViceHook.ini"))?,
                "[keys]\nreload_key=Insert\n"
            );
            config.plugins.insert("kerosene".into(), false);
            config.plugins.insert("vicemenu".into(), true);
            activate(&config)?;
            assert_eq!(
                fs::read_to_string(dir.join("ViceMenu.ini"))?,
                "[keys]\nopen=NEXT\n"
            );
            fs::write(dir.join("ViceHook.ini"), "[keys]\nconsole_key=Page Down")?;
            activate(&config)?;
            assert_eq!(
                fs::read_to_string(dir.join("ViceHook.ini"))?,
                "[keys]\nconsole_key=none"
            );
            config.plugins.clear();
            activate(&config)?;
            assert_eq!(
                fs::read_to_string(&settings)?,
                "menu_key=Page Up\nmenu_pad=RB+Left"
            );
            assert!(!dir.join("ViceMenu.ini").exists());
        }
        assert_eq!(fs::read_to_string(kr.join("settings.ini"))?, original);
        Ok(())
    }
    #[test]
    fn garage_uses_lua_preferences_without_changing_vehicles() -> Result<()> {
        let root = tempfile::tempdir()?;
        let instance = root.path();
        let active = instance.join("active");
        let dir = folder(&active.join("scripts/garage"))?;
        let cars = dir.join("garage.txt");
        fs::write(&cars, "version=3\nhotkey=F12\ncar=0xFF 1 = 车")?;
        let original = fs::read(&cars)?;
        let file = dir.join("store.json");
        garage(instance, &active, "", "F4")?;
        assert!(!file.exists());
        assert!(garage(instance, &active, "", "F12").is_err());
        garage(instance, &active, "NUMPAD0", "F4")?;
        let first = fs::read_to_string(&file)?;
        assert_eq!(first, r#"{"settings":{"hotkey":"NUMPAD0"}}"#);
        fs::write(
            &file,
            r#"{"other":[2],"settings":{"keep_last":true,"hotkey":"F11"}}"#,
        )?;
        garage(instance, &active, "END", "F12")?;
        let updated: serde_json::Value = serde_json::from_slice(&fs::read(&file)?)?;
        assert_eq!(
            updated,
            serde_json::json!({"other":[2],"settings":{"keep_last":true,"hotkey":"END"}})
        );
        assert_eq!(fs::read(&cars)?, original);
        assert_eq!(fs::read_dir(instance.join("plugin-data"))?.count(), 1);
        fs::write(&file, "bad")?;
        assert!(garage(instance, &active, "F11", "F4").is_err());
        assert_eq!(fs::read(&file)?, b"bad");
        for json in [
            r#"{"garageKey":"F4"}"#,
            r#"{"trainerKeys":{"vicemenu":"F12"},"garageKey":"F12"}"#,
        ] {
            assert!(serde_json::from_str::<Config>(json)?.validate().is_err());
        }
        Ok(())
    }
}
