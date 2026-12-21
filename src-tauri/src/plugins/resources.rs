//! Preserve the player's KR directory when changing trainers or upgrading.
//! Only the files added or changed in 0.14 need migration. Never rewrite an
//! edited translation, player settings, bookmarks, outfits, or add-on data.
use super::*;
use sha2::{Digest, Sha256};

// Size and SHA-256 of unmodified 0.13.5, 0.14.0 and 0.14.1 alpha larp
// translations (identical files listed once). A new language has no old hashes.
type Fingerprint<'a> = (u64, &'a str);
#[rustfmt::skip]
const OLD_LOCALES: &[(&str, &[Fingerprint<'_>])] = &[
    ("de-DE.ini", &[
        (1037078, "166b5bff8bfd8bbf99297068e2df3114b25d57e7c887bf0f6b853c22f00bf48c"),
        (1041469, "68700b199ef124ac25da4e081c1e7339fa1de0c8906f141e4d1bd2d3008a80f4"),
        (1058897, "4069a46f626a856e70b53590fe13fa35e76f026f3758227c51ba99f2f7a86cfe"),
    ]),
    ("en-US.ini", &[
        (1294112, "51acdf82f1001812153ff4b6745c5f3efddb44f270929905b4a180ff526a07d0"),
        (1339015, "fd4001c1230c713546bf0986951c54942643eaa8e0f61a14a45586afbbb25f69"),
        (1370842, "0462b68c805bd5660fb0452ec81ff9daa97497090b9d841b290874283f3607c3"),
    ]),
    ("es-MX.ini", &[
        (1111926, "f95290f869ed1d79cb243bc1edd2fa718ad6e2411516ee8787728da2c13d5e9e"),
        (1116257, "239a21adc0cd07cfb60df2ae0592e7e9c83b31030dc022cbf5133be6e96610bf"),
    ]),
    ("fr-FR.ini", &[
        (1108729, "b706f45d3d4b5dfb7f63b876a02e1597063f9d0bf754c11a9294d12fd6a14eb2"),
        (1113063, "354af1dc054b24c75caf2259365e2ddc81e30ea6493c459778cda8a0d7300896"),
    ]),
    ("it-IT.ini", &[
        (783061, "809363bc9401c264a88dbd530b82915662d192982c8dd619e98664079a621957"),
    ]),
    ("ko-KR.ini", &[]),
    ("pl-PL.ini", &[
        (1150346, "e09c46be7ef347dc4bae708fa9f056cf7128aed405e11e38bf542656193e5771"),
        (1154481, "de458b9820badcea78f75004b8250cc3176e981e4585ea3b1fa5e6cc5b1d3f66"),
    ]),
    ("pt-BR.ini", &[
        (1122115, "477d9277d357c420ceff9b6fd2a2ed40787fda4c08ffdfa26f366360971bf6ec"),
        (1126383, "44bf83a96666499cc6b2531dcd1a1748b618855b579271cd5e52062cc883efed"),
    ]),
    ("ru-RU.ini", &[
        (1578641, "9bc57e765bf62e82c7a8d514d4e03f8d8508131fcde7a39bb6ab748db023f641"),
        (1584433, "4f8d15beea1414a4f4bc91df63ed2b7c7a30630c60fd05b9f4677880d5712952"),
    ]),
    ("tr-TR.ini", &[
        (821132, "c326c0bfe9019954382ab691a90077564b190fc1e7ae442fb76996185051abd1"),
        (825338, "8c58f3745493a1a5ae086e46439ed7480238635a9b283994b5d8168cc7b2ca84"),
    ]),
    ("zh-CN.ini", &[
        (1137321, "c6eef4d65616381ce0d4e71667ebadceeb6fd9525557629e64cc1e2ae1592ffd"),
        (1141178, "3055977403921cbd19e682b80a48b62ff3ead7089cbdb2e187f9722ef57813dc"),
        (1167268, "c3c1ba8232d0a77075e13a0d688742eb9c1bab452e2a17f35b25824c153e6c0c"),
    ]),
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
        for &(name, stock) in OLD_LOCALES {
            let src = locales.join(name);
            if src.try_exists()? {
                refresh_locale(&src, &dest.join(name), stock)?;
            }
        }
    }
    Ok(())
}

fn refresh_locale(src: &Path, dest: &Path, stock: &[Fingerprint<'_>]) -> Result<()> {
    if dest.try_exists()? {
        let meta = plain(dest)?;
        // Avoid hashing every translation again once the profile is up to date.
        if !meta.is_file() || !stock.iter().any(|&(size, _)| size == meta.len()) {
            return Ok(());
        }
        let hash = hex::encode(Sha256::digest(fs::read(dest)?));
        if !stock.contains(&(meta.len(), hash.as_str())) {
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
        let first = hex::encode(Sha256::digest(b"stock"));
        let second = hex::encode(Sha256::digest(b"stock2"));
        let stock = [(5, first.as_str()), (6, second.as_str())];
        fs::write(&source, "new")?;
        for (before, after) in [
            ("stock", "new"),
            ("stock2", "new"),
            ("local", "local"),
            ("custom", "custom"),
        ] {
            fs::write(&current, before)?;
            refresh_locale(&source, &current, &stock)?;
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
        fs::write(source.join("it-IT.ini"), "italian")?;
        fs::write(source.join("ko-KR.ini"), "korean")?;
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
        assert_eq!(
            fs::read_to_string(current.join("locales/it-IT.ini"))?,
            "italian"
        );
        let korean = current.join("locales/ko-KR.ini");
        assert_eq!(fs::read_to_string(&korean)?, "korean");
        fs::write(&korean, "player")?;
        fs::write(current.join("locations_surveyed.txt"), "custom")?;
        activate(root, &home, &instance, &config)?;
        assert_eq!(fs::read_to_string(korean)?, "player");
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
