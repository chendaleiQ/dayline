
// The offline command never loads mods. Mirror only the launcher's three
// mod flags in the cache key. Keep every driver, shader and graphics guard.
fn dayline_manifest_env() -> impl Iterator<Item = (OsString, OsString)> {
    let mut vars: Vec<_> = std::env::vars_os().collect();
    if super::make::DAYLINE_OFFLINE.load(std::sync::atomic::Ordering::Relaxed)
        && let Some(dir) = std::env::var_os("UNIFIED_PSO_MODS_DIR")
    {
        vars.retain(|(key, _)| !["CORE_MODS_DIR", "CORE_NO_MODS", "CORE_TRAINER"]
            .iter().any(|name| key.eq_ignore_ascii_case(name)));
        vars.push(("CORE_MODS_DIR".into(), dir));
        match std::env::var("UNIFIED_PSO_MODS").as_deref() {
            Ok("kr") => vars.push(("CORE_TRAINER".into(), "1".into())),
            Ok("on") => {}
            _ => vars.push(("CORE_NO_MODS".into(), "1".into())),
        }
    }
    vars.into_iter()
}
