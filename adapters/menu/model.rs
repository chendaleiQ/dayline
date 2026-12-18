//! Core-independent state machine. Choice indices are the launcher's original
//! indices, including unsupported choices, so edits round-trip across engines.
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(crate) struct Menu {
    pub(super) groups: Vec<Group>,
    pub(super) page: usize,
    pub(super) preview: Option<usize>,
    pub(super) capture: Option<Capture>,
    pub(super) note: String,
    output: PathBuf,
}

pub(super) struct Group {
    pub(super) name: String,
    pub(super) items: Vec<Item>,
    pub(super) focus: usize,
}

pub(super) struct Item {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) description: String,
    pub(super) current: usize,
    pub(super) labels: Vec<String>,
    pub(super) native: String,
    pub(super) values: Vec<String>,
    pub(super) available: bool,
}

pub(super) struct Capture {
    pub(super) waiting: bool,
    ignored: Vec<u8>,
}

pub(super) enum Action {
    Previous,
    Next,
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
}

#[derive(Debug, PartialEq)]
pub(super) enum Effect {
    Close,
    Choose(usize),
    Bind,
    Redraw,
}

impl Capture {
    fn new() -> Self {
        Self {
            waiting: true,
            ignored: Vec::new(),
        }
    }

    pub(super) fn next(&mut self, confirm: bool, keys: &[u8], mouse: Option<u8>) -> Option<u8> {
        if self.waiting {
            if !confirm {
                self.waiting = false;
                self.ignored.extend_from_slice(keys);
            }
            return None;
        }
        self.ignored.retain(|k| keys.contains(k));
        let mut fresh = keys
            .iter()
            .copied()
            .filter(|k| !matches!(*k, 0 | 0x0e | 0x0f | 0x79 | 0xff) && !self.ignored.contains(k));
        mouse
            .or_else(|| fresh.clone().find(|k| !matches!(*k, 0x10..=0x12 | 0xa0..=0xa5)))
            .or_else(|| fresh.next())
    }
}

pub(super) fn vk_name(vk: u8) -> String {
    if vk.is_ascii_uppercase() || vk.is_ascii_digit() {
        return char::from(vk).to_string();
    }
    match vk {
        1 => "Mouse1",
        2 => "Mouse2",
        4 => "Mouse3",
        5 => "Mouse4",
        6 => "Mouse5",
        8 => "Backspace",
        9 => "Tab",
        13 => "Enter",
        16 => "Shift",
        17 => "Ctrl",
        18 => "Alt",
        20 => "CapsLock",
        32 => "Space",
        37 => "Left",
        38 => "Up",
        39 => "Right",
        40 => "Down",
        0x70..=0x7b => return format!("F{}", vk - 0x6f),
        _ => return format!("0x{vk:02X}"),
    }
    .to_owned()
}

impl Item {
    pub(super) fn binding(&self) -> Option<&str> {
        self.native.strip_prefix('@')
    }
    fn supported(&self, index: usize) -> bool {
        self.values.get(index).is_none_or(|v| v != "!")
    }

    fn step(&self, index: usize, forward: bool) -> usize {
        let n = self.labels.len();
        let delta = if forward { 1 } else { n - 1 };
        let mut k = index;
        for _ in 0..n {
            k = (k + delta) % n;
            if self.supported(k) {
                return k;
            }
        }
        index
    }
}

fn table(path: &Path) -> io::Result<String> {
    match fs::read_to_string(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        other => other,
    }
}

fn pairs(text: &str) -> HashMap<&str, &str> {
    text.trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .collect()
}

impl Menu {
    pub(super) fn load(path: &Path) -> io::Result<Menu> {
        let records = fs::read_to_string(path)?;
        let native = table(&path.with_file_name("native.tsv"))?;
        let descriptions = table(&path.with_file_name("descriptions.tsv"))?;
        let mut menu = Self::parse(&records, &native, &descriptions)?;
        menu.output = path.with_file_name("changes.tsv");
        Ok(menu)
    }

    fn parse(records: &str, native: &str, descriptions: &str) -> io::Result<Menu> {
        let native = pairs(native);
        let descriptions = pairs(descriptions);
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid F10 menu data");
        let mut seen = HashSet::new();
        let mut menu = Menu::default();
        for line in records
            .trim_start_matches('\u{feff}')
            .lines()
            .filter(|s| !s.is_empty())
        {
            let fields = line.split('\t').collect::<Vec<_>>();
            let &[id, section, label, current, available, ref choices @ ..] = fields.as_slice() else {
                return Err(invalid());
            };
            let current = current.parse::<usize>().map_err(|_| invalid())?;
            if !seen.insert(id) || id.is_empty() || current >= choices.len() || !matches!(available, "0" | "1")
            {
                return Err(invalid());
            }
            let mut data = native.get(id).copied().unwrap_or("-").split('\t');
            let key = data.next().unwrap_or("-");
            let values: Vec<_> = data.map(str::to_owned).collect();
            let binding = key.starts_with('@');
            if !binding && key != "-" && values.len() != choices.len() {
                return Err(invalid());
            }
            let available =
                available == "1" && (binding || values.is_empty() || values.iter().any(|v| v != "!"));
            let item = Item {
                id: id.into(),
                label: label.into(),
                description: descriptions.get(id).copied().unwrap_or_default().into(),
                current,
                labels: choices.iter().map(|&s| s.to_string()).collect(),
                native: key.into(),
                values,
                available,
            };
            if let Some(group) = menu.groups.iter_mut().find(|g| g.name == section) {
                group.items.push(item);
            } else {
                menu.groups.push(Group {
                    name: section.into(),
                    items: vec![item],
                    focus: 0,
                });
            }
        }
        if menu.groups.is_empty() {
            return Err(invalid());
        }
        Ok(menu)
    }

    pub(super) fn active(&self) -> &Item {
        let g = &self.groups[self.page];
        &g.items[g.focus]
    }

    pub(super) fn append(&self, value: &str) -> io::Result<()> {
        let line = format!("{}\t{value}\n", self.active().id);
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.output)?
            .write_all(line.as_bytes())
    }

    pub(super) fn finish(&mut self, index: usize, binding: Option<String>, note: &str) {
        let g = &mut self.groups[self.page];
        let item = &mut g.items[g.focus];
        if let Some(key) = binding {
            item.labels[index] = key;
        }
        item.current = index;
        self.cancel();
        self.note = note.to_owned();
    }

    pub(super) fn cancel(&mut self) {
        self.capture = None;
        self.preview = None;
        self.note.clear();
    }

    pub(super) fn act(&mut self, action: Action) -> Effect {
        use Action::*;
        self.note.clear();
        if self.groups.is_empty() {
            return if matches!(action, Back) {
                Effect::Close
            } else {
                Effect::Redraw
            };
        }
        match action {
            Back => {
                if self.preview.take().is_none() {
                    return Effect::Close;
                }
            }
            Previous | Next => {
                self.preview = None;
                let n = self.groups.len();
                self.page = (self.page + if matches!(action, Next) { 1 } else { n - 1 }) % n;
            }
            Up | Down => {
                self.preview = None;
                let g = &mut self.groups[self.page];
                let n = g.items.len();
                g.focus = (g.focus + if matches!(action, Down) { 1 } else { n - 1 }) % n;
            }
            _ if !self.active().available => self.note = "当前核心不支持此项".into(),
            Confirm if self.active().binding().is_some() => {
                self.capture = Some(Capture::new());
                return Effect::Bind;
            }
            Left | Right if self.active().binding().is_some() => self.note = "按 Enter 或 A 修改按键".into(),
            Left | Right => {
                let item = self.active();
                self.preview = Some(item.step(self.preview.unwrap_or(item.current), matches!(action, Right)));
            }
            Confirm => {
                let item = self.active();
                if let Some(k) = self.preview {
                    if item.supported(k) {
                        return Effect::Choose(k);
                    }
                }
                let next = item.step(item.current, true);
                if item.labels.len() == 2 && next != item.current {
                    return Effect::Choose(next);
                }
                self.preview = Some(if item.supported(item.current) {
                    item.current
                } else {
                    next
                });
            }
        }
        Effect::Redraw
    }
}
