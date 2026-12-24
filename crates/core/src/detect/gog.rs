use super::{Detected, Source, Values};
use std::path::{Path, PathBuf};

pub fn detect() -> Vec<Detected> {
    let galaxy = super::machine_subkeys(r"SOFTWARE\GOG.com\GalaxyClient")
        .into_iter()
        .find(|k| k.name.eq_ignore_ascii_case("paths"))
        .and_then(|k| k.get("client").map(|c| Path::new(c).join("GalaxyClient.exe")))
        .filter(|p| p.exists());
    from_registry(&super::machine_subkeys(r"SOFTWARE\GOG.com\Games"), galaxy.as_deref())
}

pub fn from_registry(keys: &[Values], galaxy: Option<&Path>) -> Vec<Detected> {
    keys.iter()
        .filter_map(|k| {
            // Expansions point at the game they belong to.
            if k.get("dependsOn").is_some() {
                return None;
            }
            let dir = PathBuf::from(k.get("path")?);
            if !dir.is_dir() {
                return None;
            }
            let id = k.get("gameID").unwrap_or(&k.name);
            let mut d = Detected::new(Source::Gog, id, k.get("gameName")?, &dir);
            let exe = PathBuf::from(k.get("exe").or(k.get("launchCommand")).unwrap_or_default().trim_matches('"'));
            d.exe = Some(exe.strip_prefix(&dir).map(Path::to_path_buf).unwrap_or(exe)).filter(|e| !e.as_os_str().is_empty());
            d.args = k.get("launchParam").unwrap_or_default().into();
            // Through Galaxy when it's there, so achievements and cloud saves keep working.
            d.launch = galaxy.map(|g| format!("\"{}\" /command=runGame /gameId={id} /path=\"{}\"", g.display(), dir.display()));
            Some(d)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_games_and_ignores_expansions_and_ghosts() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().to_string_lossy().into_owned();
        let exe = d.path().join("bin").join("witch.exe").to_string_lossy().into_owned();
        let keys = [
            Values::sample("100", &[("gameID", "100"), ("gameName", "Witch"), ("path", &p), ("exe", &exe)]),
            Values::sample("101", &[("gameName", "Witch DLC"), ("path", &p), ("dependsOn", "100")]),
            Values::sample("102", &[("gameName", "Gone"), ("path", r"Q:\gone")]),
        ];
        let v = from_registry(&keys, None);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].exe.as_deref(), Some(Path::new(r"bin\witch.exe")));
        assert!(v[0].launch.is_none());
        let g = from_registry(&keys, Some(Path::new(r"C:\G\GalaxyClient.exe")));
        assert!(g[0].launch.as_ref().unwrap().contains("/gameId=100"));
    }
}
