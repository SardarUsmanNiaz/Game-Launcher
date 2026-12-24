use super::{Detected, Source, Values};
use crate::names;
use std::path::PathBuf;

pub fn detect() -> Vec<Detected> {
    from_registry(&super::machine_subkeys(r"SOFTWARE\Ubisoft\Launcher\Installs"), &super::installed_programs())
}

pub fn from_registry(installs: &[Values], programs: &[Values]) -> Vec<Detected> {
    installs
        .iter()
        .filter_map(|k| {
            let dir = PathBuf::from(k.get("InstallDir")?.replace('/', "\\"));
            if !dir.is_dir() {
                return None;
            }
            let title = programs
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(&format!("Uplay Install {}", k.name)))
                .and_then(|p| p.get("DisplayName").map(str::to_string))
                .or_else(|| Some(names::tidy(&dir.file_name()?.to_string_lossy())))?;
            let mut d = Detected::new(Source::Ubisoft, &k.name, title, dir);
            d.launch = Some(format!("uplay://launch/{}/0", k.name));
            Some(d)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_the_title_from_installed_apps() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().to_string_lossy().replace('\\', "/") + "/";
        let i = [Values::sample("5595", &[("InstallDir", &p)]), Values::sample("1", &[("InstallDir", "Q:/gone")])];
        let u = [Values::sample("Uplay Install 5595", &[("DisplayName", "Far Isle")])];
        let v = from_registry(&i, &u);
        assert_eq!((v.len(), v[0].name.as_str(), v[0].launch.as_deref()), (1, "Far Isle", Some("uplay://launch/5595/0")));
    }
}
