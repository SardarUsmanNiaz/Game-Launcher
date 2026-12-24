use super::{Detected, Source, Values};
use std::path::{Path, PathBuf};

pub fn detect() -> Vec<Detected> {
    from_packages(&super::user_subkeys(
        r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages",
    ))
}

/// Store apps and Xbox games are the same kind of package. Only games carry `MicrosoftGame.config`.
pub fn from_packages(packages: &[Values]) -> Vec<Detected> {
    packages
        .iter()
        .filter_map(|p| {
            let dir = PathBuf::from(p.get("PackageRootFolder")?);
            let config = std::fs::read_to_string(dir.join("MicrosoftGame.config")).ok()?;
            // Name_Version_Arch_Resource_Publisher → Name_Publisher
            let parts: Vec<&str> = p.name.split('_').collect();
            let family = format!("{}_{}", parts.first()?, parts.last()?);
            let exe_tag = config.find("<Executable ").map(|i| &config[i..]).unwrap_or_default();
            let exe_tag = &exe_tag[..exe_tag.find('>').unwrap_or(exe_tag.len())];
            let app = super::xml_attr(exe_tag, "Id").unwrap_or_else(|| "Game".into());
            let visuals = config.find("<ShellVisuals").map(|i| &config[i..]).unwrap_or_default();
            let name = super::xml_attr(visuals, "DefaultDisplayName")
                .or_else(|| p.get("DisplayName").map(str::to_string))
                .filter(|n| !n.starts_with("ms-resource") && !n.starts_with('@'))
                .unwrap_or_else(|| crate::names::tidy(parts[0].rsplit('.').next().unwrap_or(parts[0])));
            let mut d = Detected::new(Source::Xbox, &family, name, real_folder(&dir));
            d.exe = super::xml_attr(exe_tag, "Name").map(PathBuf::from);
            d.launch = Some(format!(r"shell:AppsFolder\{family}!{app}"));
            Some(d)
        })
        .collect()
}

/// `C:\Program Files\WindowsApps\...` is a link to where the user installed the game.
fn real_folder(p: &Path) -> PathBuf {
    std::fs::canonicalize(p)
        .map(|c| PathBuf::from(c.to_string_lossy().trim_start_matches(r"\\?\")))
        .unwrap_or_else(|_| p.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_packages_with_a_game_config_count() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("MicrosoftGame.config"), r#"<Game configVersion="1"><ExecutableList><Executable Name="Forge.exe" Id="GameLaunch" TargetDeviceFamily="PC"/></ExecutableList><ShellVisuals DefaultDisplayName="Forge World" StoreLogo="x.png"/></Game>"#).unwrap();
        let p = d.path().to_string_lossy().into_owned();
        let v = from_packages(&[
            Values::sample("Studio.Forge_1.2.3.0_x64__abc123", &[("PackageRootFolder", &p)]),
            Values::sample("Microsoft.Calculator_1.0_x64__8wek", &[("PackageRootFolder", r"C:\Windows")]),
        ]);
        assert_eq!((v.len(), v[0].name.as_str()), (1, "Forge World"));
        assert_eq!(v[0].launch.as_deref(), Some(r"shell:AppsFolder\Studio.Forge_abc123!GameLaunch"));
    }
}
