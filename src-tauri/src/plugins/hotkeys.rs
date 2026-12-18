//! ViceHook consumes its reload/console keys before any .asi plugin sees
//! them. KR's automatic fallback can then move the menu from F4 to F12.
use super::*;
use crate::model::write;

const RESET: &str = "restore-kerosene-f4";

pub fn request(instance: &Path) -> Result<()> {
    // The trainer's files may still be parked. Apply only after the next
    // activation restores KR's own settings, never to ViceMenu's loader.
    write(&folder(instance)?.join(RESET), b"1")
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

fn assigned(line: &str) -> Option<(&str, &str)> {
    let entry = line.split([';', '#']).next()?;
    let (key, value) = entry.split_once('=')?;
    Some((key.trim(), value.trim()))
}

// Keep unknown settings, comments and section order. The plugin's INI is
// flat. The loader reads only [keys], ignoring everything in other sections.
fn edit(text: &str, loader: bool, reset: bool) -> String {
    let mut out = String::new();
    let mut keys = !loader;
    let mut found = false;
    let lines = text.trim_start_matches('\u{feff}');
    let newline = if lines.contains("\r\n") { "\r\n" } else { "\n" };
    let mut section_end = None;
    for line in lines.split_inclusive('\n') {
        let trimmed = line.trim();
        if loader && trimmed.starts_with('[') {
            keys = trimmed
                .split([';', '#'])
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("[keys]");
        }
        let mut replacement = None;
        if keys && let Some((key, value)) = assigned(line) {
            let f4 = value.eq_ignore_ascii_case("F4") || value.eq_ignore_ascii_case("0x73");
            if loader && key.eq_ignore_ascii_case("reload_key") {
                found = true;
                if reset || f4 {
                    replacement = Some("Insert");
                }
            } else if loader && key.eq_ignore_ascii_case("console_key") && f4 {
                replacement = Some("none");
            } else if !loader && key == "menu_key" {
                found = true;
                if reset || value.is_empty() || value.eq_ignore_ascii_case("auto") {
                    replacement = Some("F4");
                }
            }
        }
        if let Some(new) = replacement {
            let (prefix, tail) = line.split_once('=').unwrap();
            let before_comment = tail.split([';', '#']).next().unwrap();
            out.push_str(prefix);
            out.push('=');
            out.push_str(new);
            out.push_str(&tail[before_comment.trim_end().len()..]);
        } else {
            out.push_str(line);
        }
        if keys {
            section_end = Some(out.len());
        }
    }
    if !found && (!loader || reset || text.is_empty()) {
        let key = if loader {
            "reload_key=Insert"
        } else {
            "menu_key=F4"
        };
        let pos = section_end.unwrap_or(out.len());
        let mut addition = String::new();
        if pos > 0 && !out[..pos].ends_with('\n') {
            addition.push_str(newline);
        }
        if loader && section_end.is_none() {
            addition.push_str("[keys]");
            addition.push_str(newline);
        }
        addition.push_str(key);
        addition.push_str(newline);
        out.insert_str(pos, &addition);
    }
    out
}

pub fn apply(instance: &Path, active: &Path) -> Result<()> {
    let marker = instance.join(RESET);
    let reset = marker.try_exists()?;
    let kr = folder(&active.join("Kerosene"))?;
    for (path, loader) in [
        (active.join("ViceHook.ini"), true),
        (kr.join("settings.ini"), false),
    ] {
        let old = read(&path)?;
        let new = edit(&old, loader, reset);
        if new != old {
            if !old.is_empty() {
                let folder = folder(&instance.join("plugin-data"))?;
                let name = if loader { "ViceHook" } else { "Kerosene" };
                let backup = folder.join(format!("{name}-before-f4-{}.ini", files::stamp()));
                ensure!(!backup.try_exists()?, "已有同名快捷键备份");
                write(&backup, old.as_bytes())?;
            }
            write(&path, new.as_bytes())?;
        }
    }
    if reset {
        fs::remove_file(marker)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fix_only_conflicts_and_keep_comments_custom_bindings_and_other_sections() {
        let ini = "\u{feff}[Keys]\r\nreload_key = f4  ; old\r\nconsole_key=F8\r\n[debug]\r\nreload_key=F4";
        let fixed =
            "[Keys]\r\nreload_key =Insert  ; old\r\nconsole_key=F8\r\n[debug]\r\nreload_key=F4";
        assert_eq!(edit(ini, true, false), fixed);
        assert_eq!(edit(fixed, true, false), fixed);
        assert_eq!(
            edit("[keys]\nconsole_key=F4\n[debug]\nx=1", true, true),
            "[keys]\nconsole_key=none\nreload_key=Insert\n[debug]\nx=1"
        );
        assert_eq!(
            edit("menu_key=Home\nmenu_pad=RB+Left", false, false),
            "menu_key=Home\nmenu_pad=RB+Left"
        );
        assert_eq!(
            edit("language=zh-CN\nmenu_key=auto", false, false),
            "language=zh-CN\nmenu_key=F4"
        );
        assert_eq!(edit("", false, false), "menu_key=F4\n");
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
        request(instance)?;
        apply(instance, &active)?;
        apply(instance, &active)?;
        assert_eq!(fs::read_to_string(ini)?, "menu_key=F4\nlanguage=zh-CN");
        assert_eq!(fs::read_to_string(loader)?, "[keys]\nreload_key=Insert\n");
        assert_eq!(fs::read_dir(instance.join("plugin-data"))?.count(), 2);
        assert!(!instance.join(RESET).exists());
        Ok(())
    }
}
