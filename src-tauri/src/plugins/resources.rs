//! Preserve the player's KR directory when changing trainers or upgrading.
//! Only the files added or changed in 0.14 need migration. Never rewrite an
//! edited translation, player settings, bookmarks, outfits, or add-on data.
use super::*;
use sha2::{Digest, Sha256};

// Exact sizes and SHA-256 of the stock 0.13.5-alpha larp translations.
// The size check avoids hashing 10 MB at each launch after migration.
#[rustfmt::skip]
const OLD_LOCALES: &[(&str, u64, &str)] = &[
    ("de-DE.ini", 1037078, "166b5bff8bfd8bbf99297068e2df3114b25d57e7c887bf0f6b853c22f00bf48c"),
    ("en-US.ini", 1294112, "51acdf82f1001812153ff4b6745c5f3efddb44f270929905b4a180ff526a07d0"),
    ("es-MX.ini", 1111926, "f95290f869ed1d79cb243bc1edd2fa718ad6e2411516ee8787728da2c13d5e9e"),
    ("fr-FR.ini", 1108729, "b706f45d3d4b5dfb7f63b876a02e1597063f9d0bf754c11a9294d12fd6a14eb2"),
    ("pl-PL.ini", 1150346, "e09c46be7ef347dc4bae708fa9f056cf7128aed405e11e38bf542656193e5771"),
    ("pt-BR.ini", 1122115, "477d9277d357c420ceff9b6fd2a2ed40787fda4c08ffdfa26f366360971bf6ec"),
    ("ru-RU.ini", 1578641, "9bc57e765bf62e82c7a8d514d4e03f8d8508131fcde7a39bb6ab748db023f641"),
    ("tr-TR.ini", 821132, "c326c0bfe9019954382ab691a90077564b190fc1e7ae442fb76996185051abd1"),
    ("zh-CN.ini", 1137321, "c6eef4d65616381ce0d4e71667ebadceeb6fd9525557629e64cc1e2ae1592ffd"),
];

pub(super) fn refresh(source: &Path, current: &Path) -> Result<()> {
    if !source.try_exists()? {
        return Ok(());
    }
    plain(source)?;
    folder(current)?;
    let locations = "locations_surveyed.txt";
    if source.join(locations).try_exists()? && !current.join(locations).try_exists()? {
        plain(&source.join(locations))?;
        crate::model::write(&current.join(locations), &fs::read(source.join(locations))?)?;
    }
    let locales = source.join("locales");
    if locales.try_exists()? {
        plain(&locales)?;
        let dest = folder(&current.join("locales"))?;
        for &(name, size, hash) in OLD_LOCALES {
            let src = locales.join(name);
            if src.try_exists()? {
                refresh_locale(&src, &dest.join(name), size, hash)?;
            }
        }
    }
    Ok(())
}

fn refresh_locale(src: &Path, dest: &Path, size: u64, hash: &str) -> Result<()> {
    if dest.try_exists()? {
        let meta = plain(dest)?;
        if !meta.is_file()
            || meta.len() != size
            || hex::encode(Sha256::digest(fs::read(dest)?)) != hash
        {
            return Ok(());
        }
    }
    plain(src)?;
    crate::model::write(dest, &fs::read(src)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replace_only_unchanged_stock_translation() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let source = tmp.path().join("new");
        let current = tmp.path().join("old");
        let hash = hex::encode(Sha256::digest(b"stock"));
        fs::write(&source, "new")?;
        for (before, after) in [("stock", "new"), ("local", "local"), ("custom", "custom")] {
            fs::write(&current, before)?;
            refresh_locale(&source, &current, 5, &hash)?;
            assert_eq!(fs::read_to_string(&current)?, after);
        }
        Ok(())
    }

    #[test]
    fn upgrade_parked_kr_without_replacing_player_data() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let kr = folder(&root.join("plugins/kerosene/larp"))?;
        let source = folder(&kr.join("Kerosene/locales"))?;
        fs::write(kr.join("Kerosene.asi"), "KR")?;
        fs::write(kr.join("ViceHook.dll"), "loader")?;
        fs::write(source.join("zh-CN.ini"), "new")?;
        fs::write(kr.join("Kerosene/locations_surveyed.txt"), "hotel")?;
        let home = folder(&root.join("home"))?;
        let instance = folder(&home.join("instance"))?;
        let parked = folder(&instance.join("plugin-data/Kerosene"))?;
        fs::write(parked.join("settings.ini"), "menu_key=F4\ncustom=1\n")?;
        fs::write(parked.join("bookmarks.txt"), "player")?;
        let config = Config {
            mods: true,
            ..Config::default()
        };
        let (active, _) = activate(root, &home, &instance, &config)?;
        let current = active.join("Kerosene");
        assert_eq!(
            fs::read_to_string(current.join("locales/zh-CN.ini"))?,
            "new"
        );
        assert_eq!(
            fs::read_to_string(current.join("locations_surveyed.txt"))?,
            "hotel"
        );
        fs::write(current.join("locations_surveyed.txt"), "custom")?;
        activate(root, &home, &instance, &config)?;
        assert_eq!(
            fs::read_to_string(current.join("locations_surveyed.txt"))?,
            "custom"
        );
        assert_eq!(
            fs::read_to_string(current.join("settings.ini"))?,
            "menu_key=F4\ncustom=1\n"
        );
        assert_eq!(fs::read_to_string(current.join("bookmarks.txt"))?, "player");
        Ok(())
    }
}
