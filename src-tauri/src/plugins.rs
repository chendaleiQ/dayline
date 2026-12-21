pub mod hotkeys;
mod resources;
use crate::{
    files::{self, folder, plain},
    model::Config,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

#[derive(Serialize)]
pub struct Plugin {
    id: String,
    name: String,
    version: String,
    description: String,
    pub compatible: bool,
    enabled: bool,
    #[serde(skip)]
    dir: PathBuf,
}
fn native(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("dll") || s.eq_ignore_ascii_case("asi"))
}
pub fn list(root: &Path, home: &Path) -> Result<Vec<Plugin>> {
    let kr = root.join("plugins/kerosene/larp");
    let chaos = root.join("plugins/chaos");
    let vice = root.join("plugins/vicemenu");
    let garage = root.join("plugins/garage");
    let has_kr = kr.join("Kerosene.asi").is_file() && kr.join("ViceHook.dll").is_file();
    let has_vice = vice.join("ViceMenu.asi").is_file() && vice.join("ViceHook.dll").is_file();
    let has_lua = vice.join("ViceLua.asi").is_file();
    let mut out = vec![
        Plugin {
            id: "kerosene".into(),
            name: "Kerosene · KR".into(),
            version: "0.14.2-alpha".into(),
            description: "手柄按 RB + 十字键左打开菜单。仅供离线故事模式使用。".into(),
            compatible: has_kr,
            enabled: true,
            dir: kr,
        },
        Plugin {
            id: "chaos".into(),
            name: "Chaos · 随机事件".into(),
            version: "NaVAWU".into(),
            description: "每隔一段时间触发随机效果。依赖 KR，在修改器的扩展菜单中启动。".into(),
            compatible: has_kr && chaos.join("ChaosAddon.asi").is_file(),
            enabled: false,
            dir: chaos,
        },
        Plugin {
            id: "vicemenu".into(),
            name: "ViceMenu".into(),
            version: "0.28.1".into(),
            description: "故事模式修改器，支持 Lua 扩展。手柄按 RB + 十字键右打开菜单。".into(),
            compatible: has_vice,
            enabled: false,
            dir: vice,
        },
        Plugin {
            id: "garage".into(),
            name: "Garage · 私人车库".into(),
            version: "1.2.0".into(),
            description: "在 ViceMenu 的 Lua 模组里保存和召回车辆，保留车漆、轮圈与改装件。".into(),
            compatible: has_vice && has_lua && garage.join("scripts/garage/main.lua").is_file(),
            enabled: false,
            dir: garage,
        },
    ];
    let built_in = out.len();
    for file in fs::read_dir(folder(&home.join("plugins"))?)? {
        let path = file?.path();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if name.starts_with('.') || !plain(&path)?.is_dir() {
            continue;
        }
        out.push(Plugin {
            id: format!("user:{name}"),
            name: name.to_owned(),
            version: "本地".into(),
            description: "本地原生插件，请自行确认核心版本和依赖。".into(),
            enabled: false,
            compatible: fs::read_dir(&path)?.flatten().any(|f| native(&f.path())),
            dir: path,
        });
    }
    out[built_in..].sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}
pub fn import(home: &Path, path: &Path) -> Result<()> {
    ensure!(
        path.is_absolute() && plain(path)?.is_dir(),
        "请选择插件目录"
    );
    let name = path.file_name().context("无法使用根目录")?;
    ensure!(
        !name.to_string_lossy().starts_with('.'),
        "请使用可见的插件目录"
    );
    let dest = folder(&home.join("plugins"))?;
    ensure!(!dest.join(name).try_exists()?, "已有同名插件，请更改目录名");
    let tmp = tempfile::tempdir_in(&dest)?;
    let staged = tmp.path().join("plugin");
    files::copy_tree(path, &staged, 512 << 20)?;
    ensure!(
        fs::read_dir(&staged)?.flatten().any(|e| native(&e.path())),
        "插件目录顶层需要有 .dll 或 .asi 文件"
    );
    fs::rename(&staged, dest.join(name))?;
    Ok(())
}

/// Rebuild the search directory for each session. Do not delete users' source
/// folders. Keep runtime-created settings separately for each core and plugin.
fn selected_plugins(root: &Path, home: &Path, config: &Config) -> Result<Vec<Plugin>> {
    if !config.mods {
        return Ok(Vec::new());
    }
    Ok(list(root, home)?
        .into_iter()
        .filter(|plugin| {
            config
                .plugins
                .get(&plugin.id)
                .copied()
                .unwrap_or(plugin.enabled)
        })
        .collect())
}

// Predict the launch flags without activating a plugin or moving its files.
pub(crate) fn cache_profile(root: &Path, home: &Path, config: &Config) -> Result<&'static str> {
    let mut mode = "off";
    for plugin in selected_plugins(root, home, config)? {
        if !plugin.compatible || plugin.id == "garage" {
            continue;
        }
        for entry in fs::read_dir(&plugin.dir)? {
            let path = entry?.path();
            if native(&path) && plain(&path)?.is_file() {
                if path
                    .file_name()
                    .is_some_and(|n| n.eq_ignore_ascii_case("Kerosene.asi"))
                {
                    return Ok("kr");
                }
                mode = "on";
            }
        }
    }
    Ok(mode)
}

pub fn activate(
    root: &Path,
    home: &Path,
    instance: &Path,
    config: &Config,
) -> Result<(PathBuf, Vec<String>)> {
    let mut paused = vec![];
    let dir = folder(&instance.join("active"))?;
    let parked = folder(&instance.join("plugin-data"))?;
    let mut selected = Vec::new();
    let mut names = BTreeSet::new();
    let mut trainer = "none";
    let mut garage = false;
    for plugin in selected_plugins(root, home, config)? {
        if !plugin.compatible {
            paused.push(plugin.name);
            continue;
        }
        match plugin.id.as_str() {
            "kerosene" => trainer = "kerosene",
            "vicemenu" => trainer = "vicemenu",
            "garage" => {
                garage = true;
                continue;
            }
            _ => {}
        }
        for file in fs::read_dir(&plugin.dir)? {
            let path = file?.path();
            let name = path.file_name().unwrap().to_owned();
            let key = name.to_string_lossy().to_ascii_lowercase();
            ensure!(
                names.insert(key),
                "多个插件提供同名文件 {}",
                name.to_string_lossy()
            );
            plain(&path)?;
            selected.push((name, path));
        }
    }
    // ViceHook uses the same filename for different loader builds. Store
    // per-trainer hotkeys in a namespace that cannot select an arbitrary path.
    let owner = instance.join("active-trainer");
    let previous = fs::read_to_string(&owner).unwrap_or_default();
    if trainer == "vicemenu" {
        ensure!(!names.contains("scripts"), "ViceMenu 已占用 scripts 目录");
        names.insert("scripts".into());
        names.insert("vicemenu.ini".into());
    }
    if trainer != "none" {
        names.insert("vicehook.ini".into());
    }
    if previous != trainer && ["kerosene", "vicemenu"].contains(&previous.as_str()) {
        let src = dir.join("ViceHook.ini");
        if src.try_exists()? {
            plain(&src)?;
            fs::rename(src, parked.join(format!("{previous}-ViceHook.ini")))?;
        }
    }
    // Park disabled resources instead of deleting any files added by a mod.
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let path = entry.path();
        let meta = plain(&path)?;
        if !names.contains(&name.to_string_lossy().to_ascii_lowercase())
            || (meta.is_file() && native(&path))
        {
            let mut target = parked.join(&name);
            if native(&path) && meta.is_file() {
                use sha2::{Digest, Sha256};
                target = parked.join(format!(
                    "{:x}-{}",
                    Sha256::digest(fs::read(&path)?),
                    name.to_string_lossy()
                ));
            }
            if native(&path)
                && target.try_exists()?
                && plain(&target)?.is_file()
                && fs::read(&target)? == fs::read(&path)?
            {
                fs::remove_file(path)?;
            } else {
                if target.try_exists()? {
                    target = parked.join(format!("{}-{}", files::stamp(), name.to_string_lossy()))
                }
                fs::rename(path, target)?;
            }
        }
    }
    let restore = |src: PathBuf, dest: PathBuf| -> Result<()> {
        if src.try_exists()? && !dest.try_exists()? {
            plain(&src)?;
            fs::rename(src, dest)?;
        }
        Ok(())
    };
    if trainer != "none" {
        restore(
            parked.join(format!("{trainer}-ViceHook.ini")),
            dir.join("ViceHook.ini"),
        )?;
    }
    if trainer == "vicemenu" {
        restore(parked.join("ViceMenu.ini"), dir.join("ViceMenu.ini"))?;
        restore(parked.join("scripts"), dir.join("scripts"))?;
        let scripts = folder(&dir.join("scripts"))?;
        let dest = scripts.join("garage");
        let saved = parked.join("garage-lua");
        if garage {
            restore(saved, dest.clone())?;
            if !dest.try_exists()? {
                files::copy_tree(
                    &root.join("plugins/garage/scripts/garage"),
                    &dest,
                    512 << 20,
                )?;
            }
        } else {
            restore(dest, saved)?;
        }
    }
    crate::model::write(&owner, trainer.as_bytes())?;
    for (name, path) in selected {
        let target = dir.join(&name);
        let old = parked.join(&name);
        if target.try_exists()? {
            continue;
        }
        if !native(&target) && old.try_exists()? {
            plain(&old)?;
            fs::rename(old, target)?;
        } else if path.is_dir() {
            files::copy_tree(&path, &target, 512 << 20)?;
        } else {
            fs::copy(&path, target)?;
        }
    }
    if trainer == "kerosene" {
        resources::refresh(
            &root.join("plugins/kerosene/larp/Kerosene"),
            &dir.join("Kerosene"),
        )?;
    }
    if trainer != "none" {
        let key = config
            .trainer_keys
            .get(trainer)
            .map_or("F4", String::as_str);
        if garage && trainer == "vicemenu" {
            hotkeys::garage(instance, &dir, &config.garage_key, key)?;
        }
        hotkeys::apply(instance, &dir, trainer, key)?;
    }
    Ok((dir, paused))
}
