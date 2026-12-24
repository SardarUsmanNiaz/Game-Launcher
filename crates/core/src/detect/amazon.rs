use super::{Detected, Source};
use rusqlite::{Connection, OpenFlags};
use std::path::{Path, PathBuf};

pub fn detect() -> Vec<Detected> {
    scan(&super::local_app_data().join(r"Amazon Games\Data\Games\Sql\GameInstallInfo.sqlite"))
}

pub fn scan(db: &Path) -> Vec<Detected> {
    let Ok(c) = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY) else { return vec![] };
    let Ok(mut s) = c.prepare("SELECT Id, ProductTitle, InstallDirectory FROM DbSet WHERE Installed=1") else { return vec![] };
    let rows = s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)));
    rows.map(|r| r.flatten().collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, _, dir)| Path::new(dir).is_dir())
        .map(|(id, name, dir)| {
            let mut d = Detected::new(Source::Amazon, &id, name, PathBuf::from(dir));
            d.launch = Some(format!("amazon-games://play/{id}"));
            d
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_installed_rows() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("g.sqlite");
        let c = Connection::open(&p).unwrap();
        c.execute_batch("CREATE TABLE DbSet(Id TEXT, ProductTitle TEXT, InstallDirectory TEXT, Installed INTEGER)").unwrap();
        c.execute("INSERT INTO DbSet VALUES('a','River',?,1),('b','Lake','Q:\\x',1),('c','Sea',?,0)", [d.path().to_str().unwrap(), d.path().to_str().unwrap()]).unwrap();
        let v = scan(&p);
        assert_eq!((v.len(), v[0].launch.as_deref()), (1, Some("amazon-games://play/a")));
    }
}
