use super::{Detected, Source};
use std::path::Path;

pub fn detect() -> Vec<Detected> {
    scan(&super::program_data().join(r"Epic\EpicGamesLauncher\Data\Manifests"))
}

pub fn scan(manifests: &Path) -> Vec<Detected> {
    let mut out: Vec<Detected> = std::fs::read_dir(manifests)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("item")))
        .filter_map(|e| item(&std::fs::read_to_string(e.path()).ok()?))
        .collect();
    out.sort_by(|a, b| a.source_id.cmp(&b.source_id));
    out.dedup_by(|a, b| a.source_id == b.source_id);
    out
}

fn item(text: &str) -> Option<Detected> {
    let v: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    if v["bIsIncompleteInstall"].as_bool() == Some(true) {
        return None;
    }
    // Unreal Engine, plugins and add-ons use the same manifests as games.
    let cats: Vec<&str> = v["AppCategories"].as_array().map(|a| a.iter().filter_map(|c| c.as_str()).collect()).unwrap_or_default();
    if !cats.is_empty() && !cats.contains(&"games") {
        return None;
    }
    let (app, main) = (s("AppName"), s("MainGameAppName"));
    if app.is_empty() || (!main.is_empty() && main != app) || app.starts_with("UE_") {
        return None;
    }
    let dir = std::path::PathBuf::from(s("InstallLocation").replace('/', "\\"));
    if !dir.is_dir() {
        return None;
    }
    let mut d = Detected::new(Source::Epic, &app, s("DisplayName"), dir);
    d.exe = Some(s("LaunchExecutable")).filter(|e| !e.is_empty()).map(|e| e.replace('/', "\\").into());
    d.args = s("LaunchCommand");
    d.size = v["InstallSize"].as_u64().filter(|x| *x > 0);
    let (ns, id) = (s("CatalogNamespace"), s("CatalogItemId"));
    let target = if ns.is_empty() || id.is_empty() { app } else { format!("{ns}%3A{id}%3A{app}") };
    d.launch = Some(format!("com.epicgames.launcher://apps/{target}?action=launch&silent=true"));
    Some(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_games_and_drops_engine_addons_and_unfinished_installs() {
        let d = tempfile::tempdir().unwrap();
        let game = d.path().join("Game");
        std::fs::create_dir_all(&game).unwrap();
        let loc = game.to_string_lossy().replace('\\', "\\\\");
        let put = |f: &str, extra: &str, app: &str| {
            std::fs::write(d.path().join(f), format!(
                r#"{{"FormatVersion":0,"DisplayName":"Sky {app}","InstallLocation":"{loc}","LaunchExecutable":"bin/sky.exe","AppName":"{app}","CatalogNamespace":"ns","CatalogItemId":"it","InstallSize":123{extra}}}"#
            )).unwrap()
        };
        put("a.item", r#","AppCategories":["public","games","applications"],"MainGameAppName":"Good""#, "Good");
        put("b.item", r#","AppCategories":["public","engines"]"#, "UE_5.6");
        put("c.item", r#","AppCategories":["public","games"],"MainGameAppName":"Good""#, "Addon");
        put("d.item", r#","bIsIncompleteInstall":true"#, "Half");
        std::fs::write(d.path().join("e.item"), "{ broken").unwrap();
        let v = scan(d.path());
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].launch.as_deref(), Some("com.epicgames.launcher://apps/ns%3Ait%3AGood?action=launch&silent=true"));
        assert_eq!(v[0].exe.as_deref(), Some(Path::new(r"bin\sky.exe")));
        assert!(scan(Path::new(r"Q:\missing")).is_empty());
    }
}
