//! Canonical settings belong to a profile, never to a particular adapter.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::OnceLock,
};

pub type Values = BTreeMap<String, String>;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub core: String,
    pub game_dir: PathBuf,
    pub theme: String,
    pub profile: String,
    pub profiles: BTreeMap<String, Values>,
    pub plugins: BTreeMap<String, bool>,
    pub trainer_keys: BTreeMap<String, String>,
    pub garage_key: String,
    pub mods: bool,
    pub skip_intro: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            core: "vodka".into(),
            game_dir: PathBuf::new(),
            theme: "dark".into(),
            profile: "默认".into(),
            profiles: BTreeMap::from([("默认".into(), Values::new())]),
            plugins: BTreeMap::new(),
            trainer_keys: BTreeMap::new(),
            garage_key: String::new(),
            mods: true,
            skip_intro: true,
        }
    }
}

#[derive(Deserialize)]
pub struct Item {
    pub id: String,
    #[serde(rename = "group")]
    _group: String,
    pub label: String,
    pub description: String,
    pub kind: String,
    pub default: String,
    pub choices: Vec<Choice>,
    #[serde(flatten)]
    pub maps: BTreeMap<String, Mapping>,
}
#[derive(Deserialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
}
#[derive(Deserialize)]
pub struct Mapping {
    pub file: String,
    pub key: String,
    #[serde(default)]
    pub values: Option<Values>,
    #[serde(default)]
    pub single: bool,
}
pub fn catalog() -> &'static [Item] {
    static ALL: OnceLock<Vec<Item>> = OnceLock::new();
    ALL.get_or_init(|| {
        serde_json::from_str(include_str!("../../catalog.json"))
            .expect("invalid compiled catalogue")
    })
}
fn reserved_key(key: &str) -> bool {
    matches!(
        key.to_ascii_uppercase().as_str(),
        "F5" | "F6"
            | "F7"
            | "F8"
            | "F9"
            | "F10"
            | "0X74"
            | "0X75"
            | "0X76"
            | "0X77"
            | "0X78"
            | "0X79"
            | "0XDB"
            | "0XDD"
    )
}

fn safe_key(key: &str) -> bool {
    key.len() <= 128
        && (key.is_empty()
            || key.split(',').all(|s| {
                let part = s.trim_matches(' ');
                !part.is_empty()
                    && !reserved_key(part)
                    && part
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "+-._".contains(c))
            }))
}
impl Item {
    pub fn value<'a>(&'a self, profile: &'a Values) -> &'a str {
        profile.get(&self.id).unwrap_or(&self.default)
    }
    pub fn raw<'a>(&'a self, base: &str, value: &'a str) -> Option<&'a str> {
        let m = self.maps.get(base)?;
        if self.kind == "key" {
            return if m.single && value.contains(',') {
                value.split(',').next().map(str::trim)
            } else if value.is_empty() {
                Some("none")
            } else {
                Some(value)
            };
        }
        if value == "default" {
            return Some("default");
        }
        match &m.values {
            Some(map) => map.get(value).map(String::as_str),
            None => Some(value),
        }
    }
    pub fn valid(&self, value: &str) -> bool {
        if self.kind == "key" {
            safe_key(value)
        } else {
            self.choices.iter().any(|c| c.value == value)
        }
    }
}

pub fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().context("缺少父目录")?;
    fs::create_dir_all(parent)?;
    let mut f = tempfile::NamedTempFile::new_in(parent)?;
    f.write_all(bytes)?;
    f.as_file().sync_all()?;
    f.persist(path)
        .with_context(|| format!("无法写入 {}", path.display()))?;
    Ok(())
}
pub fn store<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    write(path, &serde_json::to_vec_pretty(value)?)
}
impl Config {
    pub fn load(home: &Path) -> Result<Self> {
        let file = home.join("config.json");
        if !file.try_exists()? {
            return Ok(Self::default());
        }
        let mut config: Self = serde_json::from_slice(&fs::read(file)?)?;
        // Old launchers offered core hotkeys even when a core ignored them.
        // Keep usable secondary keys and restore the default only if none remain.
        for profile in config.profiles.values_mut() {
            for item in catalog().iter().filter(|item| item.kind == "key") {
                if let Some(value) = profile.get_mut(&item.id)
                    && value.split(',').any(|part| reserved_key(part.trim()))
                {
                    *value = value
                        .split(',')
                        .map(str::trim)
                        .filter(|part| !reserved_key(part))
                        .collect::<Vec<_>>()
                        .join(",");
                    if value.is_empty() {
                        value.clone_from(&item.default);
                    }
                }
            }
        }
        config.validate()?;
        Ok(config)
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            matches!(self.theme.as_str(), "dark" | "light"),
            "不支持该主题"
        );
        ensure!(
            self.profiles.contains_key(&self.profile) && self.profiles.len() <= 100,
            "请选择有效方案"
        );
        for (name, values) in &self.profiles {
            ensure!(
                !name.trim().is_empty()
                    && name.chars().count() <= 40
                    && !name.chars().any(char::is_control),
                "方案名无效"
            );
            for (id, value) in values {
                if let Some(item) = catalog().iter().find(|r| &r.id == id) {
                    // Old profiles may contain choices unique to a retired core.
                    // Preserve them like unknown rows. Native mappings still
                    // reject unsupported values and never pass them to engines.
                    let retired = matches!(
                        (id.as_str(), value.as_str()),
                        ("frame_rate", "120" | "unlimited")
                            | ("resolution", "3840x1600" | "2560x1080")
                            | ("ultrawide" | "hdr", "auto")
                    );
                    ensure!(retired || item.valid(value), "{} 的值无效", item.label);
                }
            }
        }
        ensure!(
            matches!(
                self.garage_key.as_str(),
                "" | "F11" | "F12" | "NUMPAD0" | "HOME" | "END"
            ),
            "车库不支持该召车键"
        );
        ensure!(
            self.garage_key.is_empty()
                || self.trainer_keys.get("vicemenu") != Some(&self.garage_key),
            "召车键与 ViceMenu 菜单键冲突，请换一个按键"
        );
        for (trainer, key) in &self.trainer_keys {
            crate::plugins::hotkeys::binding(trainer, key)?;
        }
        ensure!(
            !self.plugins.get("chaos").copied().unwrap_or(false)
                || self.plugins.get("kerosene").copied().unwrap_or(true),
            "随机事件需要启用 Kerosene"
        );
        let enabled = |key: &str| self.plugins.get(key).copied().unwrap_or(key == "kerosene");
        ensure!(
            ["kerosene", "vicemenu"]
                .into_iter()
                .filter(|key| enabled(key))
                .count()
                <= 1,
            "一次只能选一个修改器"
        );
        ensure!(
            !enabled("garage") || enabled("vicemenu"),
            "车库需要启用 ViceMenu"
        );
        Ok(())
    }
    pub fn save(&self, home: &Path) -> Result<()> {
        self.validate()?;
        store(&home.join("config.json"), self)
    }
    pub fn values(&self) -> &Values {
        &self.profiles[&self.profile]
    }
}

fn clean(text: &str) -> String {
    text.replace(['\t', '\r', '\n'], " ")
}

#[derive(Deserialize)]
struct Page {
    group: String,
    items: Vec<String>,
}
pub fn quick_menu() -> impl Iterator<Item = (&'static str, &'static Item)> {
    static PAGES: OnceLock<Vec<Page>> = OnceLock::new();
    PAGES
        .get_or_init(|| {
            serde_json::from_str(include_str!("../../adapters/quick-menu.json")).unwrap()
        })
        .iter()
        .flat_map(|page| {
            page.items.iter().map(move |id| {
                (
                    page.group.as_str(),
                    catalog()
                        .iter()
                        .find(|row| &row.id == id)
                        .expect("invalid quick menu id"),
                )
            })
        })
}

/// A fixed catalogue order is shared by WebView and all in-process menu adapters.
pub fn menu(dir: &Path, base: &str, profile: &Values) -> Result<PathBuf> {
    let (mut rows, mut native, mut descriptions) = (String::new(), String::new(), String::new());
    for (group, item) in quick_menu() {
        let current = item.value(profile);
        let index = item
            .choices
            .iter()
            .position(|c| c.value == current)
            .unwrap_or(0);
        let mapping = item.maps.get(base);
        let mut engine_key = "-".to_owned();
        if let Some(m) = mapping {
            if item.kind == "key" {
                engine_key = format!("@{}", m.key)
            } else if m.file == "settings" {
                engine_key = m.key.clone()
            } else if matches!(
                item.id.as_str(),
                "sensitivity" | "invert_y" | "display_mode"
            ) {
                // These have live setters outside the core's picture settings.
                engine_key = "$control".to_owned()
            }
        }
        let available = u8::from(engine_key != "-");
        let id = &item.id;
        rows.push_str(&format!(
            "{id}\t{}\t{}\t{index}\t{available}",
            clean(group),
            clean(&item.label)
        ));
        native.push_str(&format!("{id}\t{engine_key}"));
        descriptions.push_str(&format!("{id}\t{}\n", clean(&item.description)));
        if item.kind == "key" {
            rows.push('\t');
            let active = item.raw(base, current).unwrap_or("none");
            rows.push_str(if active == "none" {
                "未绑定"
            } else {
                active
            });
        } else {
            for choice in &item.choices {
                rows.push('\t');
                rows.push_str(&clean(&choice.label));
                native.push('\t');
                native.push_str(item.raw(base, &choice.value).unwrap_or("!"));
            }
        }
        rows.push('\n');
        native.push('\n');
    }
    write(&dir.join("native.tsv"), native.as_bytes())?;
    write(&dir.join("descriptions.tsv"), descriptions.as_bytes())?;
    write(&dir.join("changes.tsv"), b"")?;
    let file = dir.join("menu.tsv");
    write(&file, rows.as_bytes())?;
    Ok(file)
}

/// Process complete records only. Invalid input from a plugin never becomes a
/// command argument, file path or setting name.
pub fn apply_record(config: &mut Config, base: &str, record: &str) -> Result<bool> {
    let (id, entry) = record.split_once('\t').context("菜单记录格式无效")?;
    let item = quick_menu()
        .find_map(|(_, item)| (item.id == id).then_some(item))
        .context("未知菜单项")?;
    let value = if item.kind == "key" {
        let token = entry.strip_prefix("key\t").context("无效按键")?;
        ensure!(!token.contains(','), "一次只能录入一个按键");
        // F10 on a single-key core only shows and edits the first key.
        // Keep hidden alternatives for other cores unless explicitly cleared.
        let mut keys = token.to_owned();
        if !token.is_empty() && item.maps.get(base).is_some_and(|m| m.single) {
            let current = item.value(config.values());
            if item.raw(base, current) == Some(token) {
                return Ok(false);
            }
            for other in current.split(',').skip(1).map(str::trim) {
                if !other.eq_ignore_ascii_case(token) {
                    keys.push_str(", ");
                    keys.push_str(other);
                }
            }
        }
        keys
    } else {
        item.choices
            .get(entry.parse::<usize>()?)
            .context("未知菜单值")?
            .value
            .clone()
    };
    ensure!(
        item.valid(&value) && item.raw(base, &value).is_some(),
        "当前核心不支持这项更改"
    );
    let profile = config
        .profiles
        .get_mut(&config.profile)
        .context("当前方案不存在")?;
    if value == item.value(profile) {
        return Ok(false);
    }
    if value == item.default {
        profile.remove(id);
    } else {
        profile.insert(id.into(), value);
    }
    Ok(true)
}
