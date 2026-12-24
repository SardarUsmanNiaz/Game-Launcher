use super::{Detected, Source};
use std::path::{Path, PathBuf};

pub fn detect() -> Vec<Detected> {
    scan(&super::program_data().join("Riot Games"))
}

pub fn scan(data: &Path) -> Vec<Detected> {
    let client = std::fs::read_to_string(data.join("RiotClientInstalls.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| ["rc_default", "rc_live"].iter().find_map(|k| v[*k].as_str().map(|s| PathBuf::from(s.replace('/', "\\")))))
        .filter(|p| p.exists());
    let Some(client) = client else { return vec![] };
    std::fs::read_dir(data.join("Metadata"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            // Folder names look like "valorant.live" or "league_of_legends.live".
            let id = e.file_name().to_string_lossy().into_owned();
            let (product, line) = id.split_once('.')?;
            let yaml = std::fs::read_to_string(e.path().join(format!("{id}.product_settings.yaml"))).ok()?;
            let field = |k: &str| {
                yaml.lines().find_map(|l| l.trim().strip_prefix(&format!("{k}:"))).map(|v| v.trim().trim_matches('"').replace('/', "\\"))
            };
            let dir = PathBuf::from(field("product_install_full_path").filter(|s| !s.is_empty())?);
            if !dir.is_dir() || product == "Riot Client" {
                return None;
            }
            let name = match product {
                "valorant" => "VALORANT",
                "league_of_legends" => "League of Legends",
                "bacon" => "Legends of Runeterra",
                "lion" => "2XKO",
                p => return Some((p.to_string(), line.to_string(), dir)).map(|(p, l, d)| build(&client, &p, &l, &crate::names::tidy(&p), d)),
            };
            Some(build(&client, product, line, name, dir))
        })
        .collect()
}

fn build(client: &Path, product: &str, line: &str, name: &str, dir: PathBuf) -> Detected {
    let mut d = Detected::new(Source::Riot, product, name, dir);
    d.launch = Some(format!("\"{}\" --launch-product={product} --launch-patchline={line}", client.display()));
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_product_settings() {
        let d = tempfile::tempdir().unwrap();
        let (game, client) = (d.path().join("VALORANT"), d.path().join("RiotClientServices.exe"));
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(&client, "x").unwrap();
        let f = |p: &Path| p.to_string_lossy().replace('\\', "/");
        std::fs::write(d.path().join("RiotClientInstalls.json"), format!(r#"{{"rc_default":"{}"}}"#, f(&client))).unwrap();
        let m = d.path().join("Metadata/valorant.live");
        std::fs::create_dir_all(&m).unwrap();
        std::fs::write(m.join("valorant.live.product_settings.yaml"), format!("locale_data:\n    default_locale: \"en_US\"\nproduct_install_full_path: \"{}\"\n", f(&game))).unwrap();
        let v = scan(d.path());
        assert_eq!((v.len(), v[0].name.as_str()), (1, "VALORANT"));
        assert!(v[0].launch.as_ref().unwrap().ends_with("--launch-product=valorant --launch-patchline=live"));
    }
}
