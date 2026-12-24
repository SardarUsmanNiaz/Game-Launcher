use super::{Detected, Source, Values};
use std::path::{Path, PathBuf};

pub fn detect() -> Vec<Detected> {
    let mut keys = Vec::new();
    for p in [r"SOFTWARE\EA Games", r"SOFTWARE\Origin Games", r"SOFTWARE\Electronic Arts"] {
        keys.extend(super::machine_subkeys(p));
    }
    keys.extend(super::installed_programs().into_iter().filter(|p| p.get("Publisher").is_some_and(|x| x.starts_with("Electronic Arts"))));
    from_registry(&keys)
}

pub fn from_registry(keys: &[Values]) -> Vec<Detected> {
    let mut out: Vec<Detected> = Vec::new();
    for k in keys {
        let Some(dir) = k.get("Install Dir").or(k.get("InstallLocation")).or(k.get("InstallDir")).map(PathBuf::from) else { continue };
        // Every EA game carries this file. The EA app itself doesn't.
        let Ok(xml) = std::fs::read(dir.join(r"__Installer\installerdata.xml")) else { continue };
        let xml = decode(&xml);
        if out.iter().any(|d| super::same_dir(&d.dir, &dir)) {
            continue;
        }
        let Some(id) = super::xml_text(&xml, "contentID") else { continue };
        let name = title(&xml)
            .or_else(|| k.get("DisplayName").map(str::to_string))
            .unwrap_or_else(|| k.name.clone());
        let mut d = Detected::new(Source::Ea, &id, name, &dir);
        d.exe = exe(&xml);
        d.launch = Some(format!("origin2://game/launch?offerIds={id}"));
        out.push(d);
    }
    out
}

fn decode(b: &[u8]) -> String {
    match b {
        [0xff, 0xfe, rest @ ..] => String::from_utf16_lossy(&rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        _ => String::from_utf8_lossy(b).into_owned(),
    }
}

fn title(xml: &str) -> Option<String> {
    let at = xml.find("<gameTitle locale=\"en_US\"")?;
    super::xml_text(&xml[at..], "gameTitle").filter(|t| !t.is_empty())
}

/// `[HKEY_LOCAL_MACHINE\...\Install Dir]bin\game.exe` → `bin\game.exe`
fn exe(xml: &str) -> Option<PathBuf> {
    let p = super::xml_text(xml, "filePath")?;
    let p = p.rsplit(']').next()?.trim_start_matches(['\\', '/']);
    p.to_lowercase().ends_with(".exe").then(|| Path::new(p).to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needs_the_installer_file_to_count_as_a_game() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("__Installer")).unwrap();
        std::fs::write(d.path().join(r"__Installer\installerdata.xml"), r#"<?xml version="1.0"?><DiPManifest version="4.0"><contentIDs><contentID>16425677</contentID></contentIDs><gameTitles><gameTitle locale="de_DE">Kreise</gameTitle><gameTitle locale="en_US">Circles &amp; Co</gameTitle></gameTitles><runtime><launcher uid="1"><filePath>[HKEY_LOCAL_MACHINE\SOFTWARE\EA Games\C\Install Dir]bin\circles.exe</filePath></launcher></runtime></DiPManifest>"#).unwrap();
        let p = d.path().to_string_lossy().into_owned();
        let v = from_registry(&[Values::sample("C", &[("Install Dir", &p)]), Values::sample("EA app", &[("InstallLocation", r"C:\Windows")])]);
        assert_eq!(v.len(), 1);
        assert_eq!((v[0].name.as_str(), v[0].exe.as_deref()), ("Circles & Co", Some(Path::new(r"bin\circles.exe"))));
        assert_eq!(v[0].launch.as_deref(), Some("origin2://game/launch?offerIds=16425677"));
    }
}
