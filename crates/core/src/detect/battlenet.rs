use super::{Detected, Source, Values};
use std::path::PathBuf;

/// Uninstall ids on the left, the codes `battlenet://` understands on the right.
const CODES: &[(&str, &str)] = &[
    ("wow", "WoW"), ("wow_classic", "WoW"), ("wow_classic_era", "WoW"), ("diablo3", "D3"), ("fenris", "Fen"), ("osi", "OSI"),
    ("anbs", "ANBS"), ("hs_beta", "WTCG"), ("heroes", "Hero"), ("prometheus", "Pro"), ("s1", "S1"), ("s2", "S2"),
    ("w3", "W3"), ("w1r", "W1R"), ("w2r", "W2R"), ("rtro", "RTRO"), ("wlby", "WLBY"), ("auks", "AUKS"), ("odin", "ODIN"),
    ("lazarus", "LAZR"), ("zeus", "ZEUS"), ("viper", "VIPR"), ("fore", "FORE"), ("spot", "SPOT"), ("gryphon", "GRY"), ("aris", "ARIS"),
];

pub fn detect() -> Vec<Detected> {
    from_programs(&super::installed_programs())
}

pub fn from_programs(programs: &[Values]) -> Vec<Detected> {
    programs
        .iter()
        .filter_map(|p| {
            let cmd = p.get("UninstallString")?;
            if !cmd.to_lowercase().contains("battle.net") {
                return None;
            }
            let uid = cmd.split("--uid=").nth(1)?.split([' ', '"']).next()?;
            let dir = PathBuf::from(p.get("InstallLocation")?.trim_matches('"'));
            if uid == "battle.net" || !dir.is_dir() {
                return None;
            }
            let mut d = Detected::new(Source::BattleNet, uid, p.get("DisplayName")?, dir);
            let base = uid.trim_end_matches("_enus").trim_end_matches("_engb");
            d.launch = CODES.iter().find(|(k, _)| *k == base || *k == uid).map(|(_, c)| format!("battlenet://{c}"));
            Some(d)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_uninstall_ids_to_launch_codes() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().to_string_lossy().into_owned();
        let cmd = |u: &str| format!(r#""C:\ProgramData\Battle.net\Agent\Blizzard Uninstaller.exe" --lang=enUS --uid={u} --displayname="x""#);
        let v = from_programs(&[
            Values::sample("a", &[("DisplayName", "Overwatch"), ("InstallLocation", &p), ("UninstallString", &cmd("prometheus"))]),
            Values::sample("b", &[("DisplayName", "Battle.net"), ("InstallLocation", &p), ("UninstallString", &cmd("battle.net"))]),
            Values::sample("c", &[("DisplayName", "Other"), ("InstallLocation", &p), ("UninstallString", "unins000.exe")]),
        ]);
        assert_eq!((v.len(), v[0].launch.as_deref()), (1, Some("battlenet://Pro")));
    }
}
