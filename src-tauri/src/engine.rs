use crate::{
    files::{self, TITLE, folder, plain},
    model::{self, Config, Values},
    plugins,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::OnceLock,
};
const GAME: &str = "game_scarlett_master.exe";
pub fn validate_game(path: &Path) -> Result<()> {
    ensure!(
        path.is_absolute() && path.join(GAME).is_file(),
        "请选择包含 {GAME} 的游戏目录"
    );
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Spec {
    pub id: String,
    name: String,
    version: String,
    exe: String,
    prefix: String,
    amd_exe: Option<String>,
    #[serde(default)]
    pub prebuilt: bool,
}
pub fn specs() -> &'static [Spec] {
    static ENGINES: OnceLock<Vec<Spec>> = OnceLock::new();
    ENGINES
        .get_or_init(|| serde_json::from_str(include_str!("../../adapters/engines.json")).unwrap())
}
#[derive(Clone, Deserialize, Serialize)]
pub struct External {
    pub path: PathBuf,
    pub sha: String,
    pub base: String,
    #[serde(default)]
    pub managed_mods: bool,
}
impl External {
    pub fn id(&self) -> Option<String> {
        (self.sha.len() == 64 && self.sha.bytes().all(|v| v.is_ascii_hexdigit()))
            .then(|| format!("local-{}", &self.sha[..16]))
    }
}
#[derive(Serialize)]
pub struct Core {
    pub id: String,
    pub name: String,
    pub version: String,
    pub base: String,
    pub available: bool,
    pub prebuilt: bool,
    #[serde(skip)]
    pub managed_mods: bool,
    #[serde(skip)]
    pub path: PathBuf,
    #[serde(skip)]
    pub expected: Option<String>,
}
impl Core {
    pub fn data(&self, home: &Path) -> PathBuf {
        self.instance(home).join("data")
    }
    pub fn instance(&self, home: &Path) -> PathBuf {
        home.join("sessions").join(&self.id)
    }
    pub fn shared_saves(&self) -> bool {
        self.expected.is_none() && !self.prebuilt
    }
    pub fn precompilable(&self) -> bool {
        self.expected.is_none() && !self.prebuilt
    }
}
pub struct Host {
    pub root: PathBuf,
    pub home: PathBuf,
    pub amd: bool,
    pub extra: Vec<External>,
}
impl Host {
    pub fn new(root: PathBuf, home: PathBuf, amd: bool) -> Result<Self> {
        folder(&home)?;
        let file = home.join("external.json");
        let extra = if file.try_exists()? {
            serde_json::from_slice(&fs::read(&file)?)?
        } else {
            vec![]
        };
        Ok(Self {
            root,
            home,
            amd,
            extra,
        })
    }
    pub fn cores(&self) -> Vec<Core> {
        let mut out = vec![];
        for def in specs() {
            let relative = if self.amd {
                def.amd_exe.as_ref().unwrap_or(&def.exe)
            } else {
                &def.exe
            };
            let path = self.root.join("cores").join(&def.id).join(relative);
            out.push(Core {
                id: def.id.clone(),
                base: def.id.clone(),
                name: def.name.clone(),
                version: def.version.clone(),
                available: path.is_file(),
                prebuilt: def.prebuilt,
                path,
                expected: None,
                managed_mods: true,
            });
        }
        for custom in &self.extra {
            let Some(def) = specs().iter().find(|s| s.id == custom.base) else {
                continue;
            };
            let Some(id) = custom.id() else { continue };
            out.push(Core {
                id,
                base: def.id.clone(),
                name: format!("{} · 本地", def.name),
                version: custom.sha[..8].into(),
                available: custom.path.is_file(),
                prebuilt: def.prebuilt,
                path: custom.path.clone(),
                expected: Some(custom.sha.clone()),
                managed_mods: custom.managed_mods,
            });
        }
        out
    }
    pub fn core(&self, config: &Config) -> Result<Core> {
        self.cores()
            .into_iter()
            .find(|c| c.id == config.core)
            .context("没有找到所选核心")
    }
    pub fn import(&mut self, path: &Path) -> Result<()> {
        ensure!(
            path.is_absolute() && plain(path)?.is_file(),
            "请选择本地核心文件"
        );
        let file = path.file_name().context("缺少文件名")?;
        let spec = specs()
            .iter()
            .find(|d| file.eq_ignore_ascii_case(Path::new(&d.exe).file_name().unwrap()))
            .context("只接受受支持的核心可执行文件")?;
        let path = path.canonicalize()?;
        let sha = exe_hash(&path)?;
        // Standalone LarpCity searches its own and global mods directories.
        // Only use the managed plugin selection when the engine accepts it.
        // Darner embeds its native DLL compressed inside darner.exe, so detect
        // Darner binaries via DARNER_DATA_DIR as well as DARNER_MODS_DIR.
        let bytes = fs::read(&path)?;
        let key = format!("{}_MODS_DIR", spec.prefix);
        let managed_mods = bytes.windows(key.len()).any(|s| s == key.as_bytes())
            || (spec.id == "darner"
                && bytes
                    .windows(b"DARNER_DATA_DIR".len())
                    .any(|s| s == b"DARNER_DATA_DIR"));
        ensure!(!self.extra.iter().any(|e| e.sha == sha), "该核心已经导入");
        let mut list = self.extra.clone();
        list.retain(|e| e.path != path);
        list.push(External {
            path,
            sha,
            base: spec.id.clone(),
            managed_mods,
        });
        model::store(&self.home.join("external.json"), &list)?;
        self.extra = list;
        Ok(())
    }
}

pub(crate) fn exe_hash(path: &Path) -> Result<String> {
    let len = plain(path)?.len();
    ensure!((64..=256 << 20).contains(&len), "核心文件大小异常");
    let bytes = fs::read(path)?;
    ensure!(bytes.starts_with(b"MZ"), "不是 Windows 程序");
    let pe = u32::from_le_bytes(bytes[60..64].try_into()?) as usize;
    ensure!(
        bytes.get(pe..pe + 6) == Some(b"PE\0\0\x64\x86"),
        "请选择 Windows x64 程序"
    );
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

#[derive(Default)]
struct Native {
    ini: BTreeMap<String, Values>,
    env: Values,
    args: Values,
    skipped: Vec<String>,
}
impl Native {
    fn translate(base: &str, profile: &Values) -> Result<Self> {
        let mut plan = Self::default();
        if base == "larp" {
            let controls = plan.ini.entry("controls".into()).or_default();
            for (k, v) in [
                ("profile", "custom"),
                ("pad_layout", "classic"),
                ("keyboard_driving", "1"),
            ] {
                controls.insert(k.into(), v.into());
            }
        }
        if !matches!(base, "larp" | "darner") {
            plan.ini
                .entry("controls".into())
                .or_default()
                .insert("Sensitivity".into(), "0.135".into());
        }
        for def in model::catalog() {
            let value = def.value(profile);
            let Some(raw) = def.raw(base, value) else {
                if profile.contains_key(&def.id) {
                    plan.skipped.push(def.label.clone());
                }
                continue;
            };
            if raw == "default" {
                continue;
            }
            let Some(mapping) = def.maps.get(base) else {
                continue;
            };
            let fields = match mapping.file.as_str() {
                "env" => &mut plan.env,
                "arg" => &mut plan.args,
                "controls" | "menu" | "settings" => {
                    plan.ini.entry(mapping.file.clone()).or_default()
                }
                _ => anyhow::bail!("不支持的设置类型 {}", mapping.file),
            };
            ensure!(!raw.contains(['\r', '\n', '\0']), "设置值含非法字符");
            fields.insert(mapping.key.clone(), raw.to_owned());
        }
        Ok(plan)
    }
    fn write(&self, base: &str, title: &Path) -> Result<PathBuf> {
        if base == "darner" {
            let mut body = String::from("[picture]\r\n");
            if let Some(fields) = self.ini.get("settings") {
                for (key, value) in fields {
                    body.push_str(&format!("{key} = {value}\r\n"));
                }
            }
            model::write(&title.join("settings.ini"), body.as_bytes())?;
            return Ok(PathBuf::new());
        }
        let bindings = if base == "larp" {
            "controls.ini"
        } else {
            "bindings.ini"
        };
        for (kind, name) in [
            ("settings", "settings.ini"),
            ("controls", bindings),
            ("menu", "menu_style.ini"),
        ] {
            if kind == "menu" && base != "larp" {
                continue;
            }
            let mut body = String::new();
            if kind == "settings" {
                body.push_str("[picture]\r\n")
            }
            if let Some(fields) = self.ini.get(kind) {
                for (key, value) in fields {
                    body.push_str(&format!("{key} = {value}\r\n"))
                }
            }
            // These are generated files in our private session. Original INIs,
            // including those of standalone or imported engines, are untouched.
            model::write(&title.join(name), body.as_bytes())?;
        }
        Ok(title.join(bindings))
    }
}

fn file_digest(path: &Path) -> Result<[u8; 32]> {
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(path)?, &mut hash)?;
    Ok(hash.finalize().into())
}

// Built-in Darner writes its generated `native/` folder beside `darner.exe`.
// Stage it inside the mutable session directory so the install tree stays clean.
fn stage_darner(source: &Path, instance: &Path) -> Result<PathBuf> {
    let runtime = folder(&instance.join("runtime"))?;
    let copy_if_changed = |src: &Path, dest: &Path| -> Result<()> {
        if dest.try_exists()?
            && plain(dest)?.is_file()
            && file_digest(dest)? == file_digest(src)?
        {
            return Ok(());
        }
        let mut tmp = tempfile::NamedTempFile::new_in(&runtime)?;
        std::io::copy(&mut fs::File::open(src)?, &mut tmp)?;
        tmp.as_file().sync_all()?;
        tmp.persist(dest)
            .with_context(|| format!("无法准备 {}", dest.display()))?;
        Ok(())
    };
    let exe = runtime.join("darner.exe");
    copy_if_changed(source, &exe)?;
    if let Some(dir) = source.parent() {
        for dll in ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"] {
            let src = dir.join(dll);
            if src.is_file() {
                copy_if_changed(&src, &runtime.join(dll))?;
            }
        }
    }
    Ok(exe)
}

pub struct Launch {
    pub cmd: Command,
    pub log: PathBuf,
    pub changes: Option<PathBuf>,
    pub native_exe: Option<PathBuf>,
    pub skipped: Vec<String>,
    pub base: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preparation {
    Shaders,
    Pipelines,
}

pub fn prepare(host: &Host, config: &Config) -> Result<Launch> {
    command(host, config, None)
}

pub fn command(host: &Host, config: &Config, offline: Option<Preparation>) -> Result<Launch> {
    config.validate()?;
    validate_game(&config.game_dir)?;
    let core = host.core(config)?;
    ensure!(core.available, "此核心未安装或不适用于当前显卡");
    if let Some(sha) = &core.expected {
        ensure!(
            &exe_hash(&core.path)? == sha,
            "外部核心发生更改，请重新导入确认"
        );
    }
    let def = specs()
        .iter()
        .find(|d| d.id == core.base)
        .context("未识别核心")?;
    let base = core.base.as_str();
    let prefix = &def.prefix;
    let bin = core.path.parent().context("缺少核心目录")?;
    let cwd = if base == "larp"
        && bin
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("bin"))
    {
        bin.parent().context("LARP 路径无效")?
    } else {
        bin
    };
    let instance = folder(&core.instance(&host.home))?;
    // Keep the preparation process away from saves, F10 and mod folders.
    // Its translated settings and actual GPU cache match a normal launch.
    let data = if offline.is_some() {
        ensure!(core.precompilable(), "预编译仅支持内置核心");
        folder(&instance.join("preparation"))?
    } else {
        folder(&core.data(&host.home))?
    };
    let program = if base == "darner" && core.expected.is_none() {
        stage_darner(&core.path, &instance)?
    } else {
        core.path.clone()
    };
    let run_bin = program.parent().context("缺少核心目录")?;
    let cwd = if base == "darner" { run_bin } else { cwd };
    let title = folder(&data.join(TITLE))?;
    let cache = folder(&instance.join(if host.amd { "cache-amd" } else { "cache" }))?;
    if !def.prebuilt {
        folder(&cache.join("shaders"))?;
    }
    let shaders = if def.prebuilt {
        None
    } else {
        let dir = bin.join("shader-replace");
        ensure!(
            dir.is_dir()
                && fs::read_dir(&dir)?
                    .flatten()
                    .any(|e| e.path().extension().is_some_and(|v| v == "dxil")),
            "缺少核心配套的着色器，请完整解压"
        );
        Some(dir)
    };
    let plan = Native::translate(base, config.values())?;
    let bindings = plan.write(base, &title)?;
    let mut cmd = Command::new(&program);
    cmd.current_dir(cwd).stdin(Stdio::null());
    for (k, _) in std::env::vars_os() {
        let key = k.to_string_lossy().to_ascii_uppercase();
        if ["KOVAK_", "LARP_", "VODKA_", "DARNER_", "UNIFIED_"]
            .iter()
            .any(|p| key.starts_with(p))
        {
            cmd.env_remove(k);
        }
    }
    cmd.env("NO_COLOR", "1")
        .env(format!("{prefix}_DATA_DIR"), &data)
        .env(format!("{prefix}_GAME_DIR"), &config.game_dir)
        .env(format!("{prefix}_CACHE_DIR"), &cache);
    if base == "darner" {
        cmd.env("DARNER_HOME", &instance)
            .env("DARNER_LANGUAGE", "zh-CN");
    }
    if let Some(shaders) = shaders {
        cmd.env(format!("{prefix}_SHADER_REPLACE"), shaders);
    }
    cmd.envs(plan.env);
    let kind = match offline {
        None => core.id.clone(),
        Some(Preparation::Shaders) => format!("{}-shaders", core.id),
        Some(Preparation::Pipelines) => format!("{}-pipelines", core.id),
    };
    let log = folder(&host.home.join("logs"))?.join(format!("{}-{}.log", kind, files::stamp()));
    let writer = fs::File::create_new(&log)?;
    cmd.stdout(writer.try_clone()?).stderr(writer);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    for (key, dir, dll) in [
        ("DLSS_PATH", "dlss", "nvngx_dlss.dll"),
        ("FSR_PATH", "fsr", "amd_fidelityfx_loader_dx12.dll"),
        (
            "XESS_PATH",
            "xess",
            if base == "darner" {
                "libxess_fg.dll"
            } else {
                "libxess.dll"
            },
        ),
        ("STREAMLINE_DIR", "streamline", "sl.interposer.dll"),
    ] {
        if base == "larp" && key == "XESS_PATH" {
            continue;
        }
        // A previous installation may still contain outdated local copies.
        // Keep imported cores on their own runtimes and cache paths.
        let common = host.root.join("cores/common").join(dir);
        if core.expected.is_none() && matches!(dir, "fsr" | "xess") && common.join(dll).is_file() {
            cmd.env(format!("{prefix}_{key}"), common);
            continue;
        }
        if let Some(path) = [
            bin.join(dir),
            host.root.join("runtimes").join(dir),
            host.home.join("runtimes").join(dir),
            config.game_dir.join("bin").join(dir),
        ]
        .into_iter()
        .find(|p| p.join(dll).is_file())
        {
            cmd.env(format!("{prefix}_{key}"), path);
        }
    }
    if !def.prebuilt {
        let theme = if config.theme == "light" {
            "paper"
        } else {
            "ember"
        };
        cmd.env("LARP_OVERLAY_THEME", theme);
        if base == "kovak" {
            cmd.env("KOVAK_OVERLAY_THEME", theme);
        }
    }
    if let Some(pass) = offline {
        cmd.env(format!("{prefix}_NO_MODS"), "1");
        match pass {
            Preparation::Shaders => {
                cmd.arg("prepare-shaders")
                    .arg(&config.game_dir)
                    .args(["--prepare-mode", "full"]);
            }
            Preparation::Pipelines => {
                cmd.arg("dayline-pipelines")
                    .env("UNIFIED_PSO_MODS_DIR", instance.join("active"))
                    .env(
                        "UNIFIED_PSO_MODS",
                        plugins::cache_profile(&host.root, &host.home, config)?,
                    );
                if let Some((dir, name)) = crate::history::select(host, &core) {
                    cmd.env("UNIFIED_PSO_SEED", dir)
                        .env("UNIFIED_PSO_SEED_NAME", name);
                }
            }
        }
        // VODKA keys offline pipeline checks by console model.
        if base == "vodka"
            && let Some(console) = plan.args.get("--console")
        {
            cmd.arg("--console").arg(console);
        }
        return Ok(Launch {
            cmd,
            log,
            base: core.base,
            changes: None,
            native_exe: None,
            skipped: vec![],
        });
    }
    if core.shared_saves() {
        let shared = crate::saves::ready(host, &core)?;
        cmd.env("UNIFIED_SAVES_DIR", shared.join(TITLE).join("saves"));
    }
    let mut selection = config.clone();
    selection.mods &= core.managed_mods;
    let (active, mut paused) = plugins::activate(&host.root, &host.home, &instance, &selection)?;
    if config.mods && !core.managed_mods {
        paused.push("此本地核心不支持独立模组目录，已关闭模组".into());
    }
    cmd.env("VICEHOOK_GAME_DIR", &config.game_dir)
        .env("VODKA_KEROSENE_LANGUAGE", "zh-CN")
        .env(format!("{prefix}_MODS_DIR"), &active);
    let has_mods = selection.mods
        && fs::read_dir(&active)?.flatten().any(|entry| {
            entry.path().extension().is_some_and(|ext| {
                ext.eq_ignore_ascii_case("dll") || ext.eq_ignore_ascii_case("asi")
            })
        });
    if !has_mods {
        cmd.env(format!("{prefix}_NO_MODS"), "1");
    }
    if base == "darner" {
        cmd.arg("run").arg(config.game_dir.join(GAME));
        for (flag, value) in plan.args {
            cmd.arg(flag).arg(value);
        }
        return Ok(Launch {
            cmd,
            log,
            changes: None,
            native_exe: Some(run_bin.join("native").join("darner.exe")),
            skipped: plan.skipped.into_iter().chain(paused).collect(),
            base: core.base,
        });
    }
    let menu = model::menu(&instance, base, config.values())?;
    cmd.env("VODKA_LANGUAGE_EXPLICIT", "1")
        .env("VODKA_OVERLAY_LANGUAGE", "zh-CN")
        .env("UNIFIED_MENU_FILE", &menu)
        .env(
            format!(
                "{prefix}_{}",
                if base == "larp" {
                    "CONTROLS_INI"
                } else {
                    "MNK_BINDINGS"
                }
            ),
            &bindings,
        );
    if base == "larp" && config.values().get("ds_input").is_some_and(|v| v == "sdl") {
        ensure!(bin.join("sdl/SDL3.dll").is_file(), "缺少 SDL3 运行库");
        cmd.env("LARP_SDL_PATH", bin.join("sdl"));
    }
    if config.mods && active.join("Kerosene.asi").is_file() {
        cmd.env(format!("{prefix}_TRAINER"), "1");
    }
    cmd.arg("run")
        .arg(config.game_dir.join(GAME))
        .arg("--execute");
    for (flag, value) in plan.args {
        cmd.arg(flag).arg(value);
    }
    cmd.arg("--");
    if config.skip_intro {
        cmd.arg("-skipToIIS");
    }
    Ok(Launch {
        cmd,
        log,
        changes: Some(menu.with_file_name("changes.tsv")),
        native_exe: None,
        skipped: plan.skipped.into_iter().chain(paused).collect(),
        base: core.base,
    })
}
