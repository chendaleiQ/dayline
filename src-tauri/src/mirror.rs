//! The stock Bogdy build has no Unified menu callbacks. Observe only changes
//! made in this launcher's private copy, never a standalone engine's INIs.
use crate::model::{self, Config, Values};
use anyhow::{Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub struct Mirror {
    title: PathBuf,
    initial: [Values; 2],
    protected: std::collections::BTreeSet<String>,
}

fn read(path: &Path) -> Result<Values> {
    ensure!(crate::files::plain(path)?.len() <= 1 << 20, "核心配置过大");
    let text = fs::read_to_string(path)?;
    Ok(text
        .trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| {
            let line = line.split([';', '#']).next()?.trim();
            if line.starts_with('[') {
                return None;
            }
            let (key, value) = line.split_once('=')?;
            Some((key.trim().to_ascii_lowercase(), value.trim().to_owned()))
        })
        .collect())
}

fn key_name(key: &str) -> String {
    let lower = key.trim().to_ascii_lowercase();
    let vk = match lower.as_str() {
        "lshift" => 0xA0,
        "rshift" => 0xA1,
        "lctrl" => 0xA2,
        "rctrl" => 0xA3,
        "lalt" => 0xA4,
        "ralt" => 0xA5,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "home" => 0x24,
        "end" => 0x23,
        "insert" => 0x2D,
        "delete" => 0x2E,
        "semicolon" => 0xBA,
        "equals" => 0xBB,
        "comma" => 0xBC,
        "minus" => 0xBD,
        "period" => 0xBE,
        "slash" => 0xBF,
        "grave" => 0xC0,
        "lbracket" => 0xDB,
        "backslash" => 0xDC,
        "rbracket" => 0xDD,
        "quote" => 0xDE,
        s if s.starts_with("num") && s.len() == 4 && s.as_bytes()[3].is_ascii_digit() => {
            0x60 + s.as_bytes()[3] - b'0'
        }
        _ => return key.trim().to_owned(),
    };
    format!("0x{vk:02X}")
}
impl Mirror {
    fn snapshot(title: &Path) -> Result<[Values; 2]> {
        Ok([
            read(&title.join("settings.ini"))?,
            read(&title.join("bindings.ini"))?,
        ])
    }
    pub fn new(title: &Path) -> Result<Self> {
        Ok(Self {
            title: title.to_owned(),
            initial: Self::snapshot(title)?,
            protected: Default::default(),
        })
    }
    pub fn protect(&mut self, id: &str) {
        self.protected.insert(id.to_owned());
    }
    pub fn sync_controls(&self, config: &Config) -> Result<()> {
        crate::engine::sync_bindings(config, &self.title)
    }
    pub fn apply(&self, config: &mut Config) -> Result<bool> {
        let after = Self::snapshot(&self.title)?;
        let mut changed = false;
        let profile = config.profiles.get_mut(&config.profile).unwrap();
        for item in model::catalog() {
            if self.protected.contains(&item.id) {
                continue;
            }
            let Some(map) = item.maps.get("bogdy") else {
                continue;
            };
            let (idx, key) = match map.file.as_str() {
                "settings" => (0, map.key.to_ascii_lowercase()),
                "controls" => (1, map.key.to_ascii_lowercase()),
                "env" if item.id == "resolution" => (0, "resolution".to_owned()),
                _ => continue,
            };
            let before = self.initial[idx].get(&key);
            let now = after[idx].get(&key);
            if now == before
                || (before.is_none() && item.raw("bogdy", item.value(profile)).is_none())
            {
                continue;
            }
            // A truncated file on an abnormal exit must not clear a whole profile.
            if now.is_none() && after[idx].is_empty() {
                continue;
            }
            let raw = now.map(String::as_str).unwrap_or("default");
            let value =
                if raw.eq_ignore_ascii_case("default") {
                    item.default.clone()
                } else if item.kind == "key" {
                    if raw.eq_ignore_ascii_case("none") {
                        String::new()
                    } else {
                        raw.split(',').map(key_name).collect::<Vec<_>>().join(", ")
                    }
                } else {
                    let Some(choice) = item.choices.iter().find(|c| {
                        item.raw("bogdy", &c.value).is_some_and(|s| s.eq_ignore_ascii_case(raw)
                        || matches!((s.parse::<f64>(),raw.parse::<f64>()),(Ok(a),Ok(b)) if a==b))
                    }) else {
                        continue;
                    };
                    choice.value.clone()
                };
            if !item.valid(&value)
                || item.raw("bogdy", &value).is_none()
                || item.value(profile) == value
            {
                continue;
            }
            if value == item.default {
                profile.remove(&item.id);
            } else {
                profile.insert(item.id.clone(), value);
            }
            changed = true;
        }
        if let Some(val) = after[0]
            .get("skip_intro")
            .filter(|v| self.initial[0].get("skip_intro") != Some(v))
        {
            let skip = match val.to_ascii_lowercase().as_str() {
                "on" | "1" | "true" => true,
                "off" | "0" | "false" => false,
                _ => config.skip_intro,
            };
            changed |= config.skip_intro != skip;
            config.skip_intro = skip;
        }
        Ok(changed)
    }
}
