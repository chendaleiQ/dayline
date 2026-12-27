//! Preserve the player's KR directory when changing trainers or upgrading.
//! Only the files added or changed in 0.14 need migration. Never rewrite an
//! edited translation, player settings, bookmarks, outfits, or add-on data.
use super::*;
use sha2::{Digest, Sha256};

// Size and SHA-256 of unmodified 0.13.5, 0.14.0, 0.14.1, 0.14.2 and 0.14.5
// alpha larp resources (identical files listed once).
type Fingerprint<'a> = (u64, &'a str);
#[rustfmt::skip]
const OLD_LOCALES: &[(&str, &[Fingerprint<'_>])] = &[
    ("de-DE.ini", &[
        (1037078, "166b5bff8bfd8bbf99297068e2df3114b25d57e7c887bf0f6b853c22f00bf48c"),
        (1041469, "68700b199ef124ac25da4e081c1e7339fa1de0c8906f141e4d1bd2d3008a80f4"),
        (1058897, "4069a46f626a856e70b53590fe13fa35e76f026f3758227c51ba99f2f7a86cfe"),
        (1208502, "5921a46b3b84745fc3cbd0ea6995862deb29c7faba43532923e76a34e4a2bacf"),
        (1210851, "d70ae4d0fe660dee1e28fdfd64d271a5923a7f2a54e7ee7e935178f58fb0a1c7"),
    ]),
    ("en-US.ini", &[
        (1294112, "51acdf82f1001812153ff4b6745c5f3efddb44f270929905b4a180ff526a07d0"),
        (1339015, "fd4001c1230c713546bf0986951c54942643eaa8e0f61a14a45586afbbb25f69"),
        (1370842, "0462b68c805bd5660fb0452ec81ff9daa97497090b9d841b290874283f3607c3"),
        (1373407, "443e6f2980e9809a609a46cf69bb3a336c9002d742a34f2edeb2c629baabd4bf"),
        (1375271, "265276c2a434a784a559687df2dd4bd30a305a9e441b8fa22764de9f980a7447"),
    ]),
    ("es-MX.ini", &[
        (1111926, "f95290f869ed1d79cb243bc1edd2fa718ad6e2411516ee8787728da2c13d5e9e"),
        (1116257, "239a21adc0cd07cfb60df2ae0592e7e9c83b31030dc022cbf5133be6e96610bf"),
        (1280825, "7280d204d759b8bfb423fa63ab0c39d32a42fc316907d83fe526f4ccd3145e17"),
        (1283296, "d4074b1d0781138928361b4cc7830e7fdf044bf16a3e9fdf375fb8ff0adf18e1"),
    ]),
    ("fr-FR.ini", &[
        (1108729, "b706f45d3d4b5dfb7f63b876a02e1597063f9d0bf754c11a9294d12fd6a14eb2"),
        (1113063, "354af1dc054b24c75caf2259365e2ddc81e30ea6493c459778cda8a0d7300896"),
        (1284826, "16ef0da41a76184a6dbf8caf95d41e30fda7ac0a51ce78b44c91b50620dd340e"),
        (1287254, "89778d4bac76df4e4ce1e4233432c9759e3270013a370b1ca960176887b83b94"),
    ]),
    ("it-IT.ini", &[
        (783061, "809363bc9401c264a88dbd530b82915662d192982c8dd619e98664079a621957"),
        (1307891, "417c5aef3fa2713198b51cf6c4c3eeebf5372cd718d5c97e88dbeb73e5a4cf9e"),
        (1310291, "b9a3bbe71bcae99d7754c6af22429c1de901571f3948bd5847c8512c43db0d46"),
    ]),
    ("ko-KR.ini", &[
        (1339604, "61781b4c3ff921b158e9a03fb9a9732d204178dc6cd6ed7c7bb4d4a8055217f7"),
        (1342056, "39bb3c38ec7ba19b3666956f66ecb966f9b0449ee534f2e5b4550864e41dfdad"),
    ]),
    ("pl-PL.ini", &[
        (1150346, "e09c46be7ef347dc4bae708fa9f056cf7128aed405e11e38bf542656193e5771"),
        (1154481, "de458b9820badcea78f75004b8250cc3176e981e4585ea3b1fa5e6cc5b1d3f66"),
        (1284794, "36f425dec534bb6697d2e9095ea942a19524724e921d9a2e68885b2ae72efefb"),
        (1287174, "ee372c5a943afdd02c9cd1e139c9251c613f2a98a56ee99c9ad14f22187fceb0"),
    ]),
    ("pt-BR.ini", &[
        (1122115, "477d9277d357c420ceff9b6fd2a2ed40787fda4c08ffdfa26f366360971bf6ec"),
        (1126383, "44bf83a96666499cc6b2531dcd1a1748b618855b579271cd5e52062cc883efed"),
        (1288187, "1901ec0516cfed664ea9385183ac25cf68b9cbebfa1eabb21e299d2dc7a1e0f8"),
        (1290526, "5120682e153e1d959e06fec50bbf36fc450510c49c050767cd1bdcfdd69e2d4e"),
    ]),
    ("ru-RU.ini", &[
        (1578641, "9bc57e765bf62e82c7a8d514d4e03f8d8508131fcde7a39bb6ab748db023f641"),
        (1584433, "4f8d15beea1414a4f4bc91df63ed2b7c7a30630c60fd05b9f4677880d5712952"),
        (1813135, "83f39ab1710a2c30d64821bf1a027fce4de168659fb6478aa05351d1cee26816"),
        (1816495, "42eb616d796d86c55ce9c6ea918ffd3f813d2915be0d113078f2e56517607639"),
    ]),
    ("tr-TR.ini", &[
        (821132, "c326c0bfe9019954382ab691a90077564b190fc1e7ae442fb76996185051abd1"),
        (825338, "8c58f3745493a1a5ae086e46439ed7480238635a9b283994b5d8168cc7b2ca84"),
        (1232398, "e5208fb60a08baaaa9c0552f8b345504b0a10903ec1e02884b65f3106853b00c"),
        (1234667, "b7d52735276e6fa8f5596ddc914eeefd93585dad196a21685bcf62184a2327ae"),
    ]),
    ("zh-CN.ini", &[
        (1137321, "c6eef4d65616381ce0d4e71667ebadceeb6fd9525557629e64cc1e2ae1592ffd"),
        (1141178, "3055977403921cbd19e682b80a48b62ff3ead7089cbdb2e187f9722ef57813dc"),
        (1167268, "c3c1ba8232d0a77075e13a0d688742eb9c1bab452e2a17f35b25824c153e6c0c"),
        (1278698, "25b1569412a12828f6328f0853986cd9703199f0b988131f1cb52301544980a2"),
        (1280796, "2128fc56e0a19163eec1f2202d643929166a559490e68e76779e8149b73f2640"),
    ]),
];

pub(super) fn refresh(source: &Path, current: &Path) -> Result<()> {
    if !source.try_exists()? {
        return Ok(());
    }
    plain(source)?;
    folder(current)?;
    refresh_file(source, current, "locations_surveyed.txt", &[])?;
    refresh_file(
        source,
        current,
        "vehicle_parts.txt",
        &[(
            707250,
            "87cbf962531a55ee1f863475aaa4d69c3ce7d858577d7453526d044400f725f0",
        )],
    )?;
    refresh_file(
        source,
        current,
        "weapons.txt",
        &[(
            18704,
            "b6fc437fe6f6f6b85bda57c35f459a2b7113be2920da51689b6ef88656e5fc9a",
        )],
    )?;
    let locales = source.join("locales");
    if locales.try_exists()? {
        plain(&locales)?;
        let dest = folder(&current.join("locales"))?;
        for &(name, stock) in OLD_LOCALES {
            refresh_file(&locales, &dest, name, stock)?;
        }
    }
    Ok(())
}

fn refresh_file(
    source: &Path,
    current: &Path,
    name: &str,
    stock: &[Fingerprint<'_>],
) -> Result<()> {
    let src = source.join(name);
    if !src.try_exists()? {
        return Ok(());
    }
    let dest = current.join(name);
    if dest.try_exists()? {
        let meta = plain(&dest)?;
        // Avoid hashing every resource again once the profile is up to date.
        if !meta.is_file() || !stock.iter().any(|&(size, _)| size == meta.len()) {
            return Ok(());
        }
        let hash = hex::encode(Sha256::digest(fs::read(&dest)?));
        if !stock.contains(&(meta.len(), hash.as_str())) {
            return Ok(());
        }
    }
    plain(&src)?;
    crate::model::write(&dest, &fs::read(src)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replace_only_unchanged_stock_translation() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let source = folder(&tmp.path().join("new"))?;
        let current = folder(&tmp.path().join("old"))?;
        let first = hex::encode(Sha256::digest(b"stock"));
        let second = hex::encode(Sha256::digest(b"stock2"));
        let stock = [(5, first.as_str()), (6, second.as_str())];
        fs::write(source.join("zh-CN.ini"), "new")?;
        for (before, after) in [
            ("stock", "new"),
            ("stock2", "new"),
            ("local", "local"),
            ("custom", "custom"),
        ] {
            fs::write(current.join("zh-CN.ini"), before)?;
            refresh_file(&source, &current, "zh-CN.ini", &stock)?;
            assert_eq!(fs::read_to_string(current.join("zh-CN.ini"))?, after);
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
        fs::write(kr.join("Kerosene/vehicle_parts.txt"), "armour")?;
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
        let parts = current.join("vehicle_parts.txt");
        assert_eq!(fs::read_to_string(&parts)?, "armour");
        fs::write(&parts, vec![b'x'; 707250])?;
        let korean = current.join("locales/ko-KR.ini");
        assert_eq!(fs::read_to_string(&korean)?, "korean");
        fs::write(&korean, "player")?;
        fs::write(current.join("locations_surveyed.txt"), "custom")?;
        activate(root, &home, &instance, &config)?;
        assert_eq!(fs::read_to_string(korean)?, "player");
        assert!(fs::read(parts)? == vec![b'x'; 707250]);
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
