//! Light types at hand for any show, kept as one file each.

use lichtpult_core::{patch, Profile};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use uuid::Uuid;

#[derive(Default)]
pub struct Library {
    /// None keeps them until the program ends.
    dir: Option<PathBuf>,
    types: Arc<Vec<Arc<Profile>>>,
}

/// Where this computer keeps the light types. `LICHTPULT_LIGHTS` overrides it.
pub fn folder() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(dir) = var("LICHTPULT_LIGHTS") {
        return Some(dir);
    }
    if let Some(dir) = portable(std::env::current_exe().ok()?.parent()?).filter(|_| cfg!(windows)) {
        return Some(dir);
    }
    let base = if cfg!(target_os = "macos") {
        var("HOME")?.join("Library/Application Support")
    } else if cfg!(windows) {
        var("APPDATA")?
    } else {
        var("XDG_DATA_HOME").or_else(|| Some(var("HOME")?.join(".local/share")))?
    };
    Some(base.join("Lichtpult/lights"))
}

/// Until 0.2.0 the program was called Lichtwerk. Takes over what it kept, once,
/// when the program starts. Without a new folder nothing can be overwritten.
pub fn take_over() {
    if let Some(new) = folder().as_deref().and_then(Path::parent) {
        rename_old(new);
    }
}

fn rename_old(new: &Path) {
    let old = new.with_file_name("Lichtwerk");
    if new.file_name().is_some_and(|n| n == "Lichtpult") && !new.exists() && old.is_dir() {
        let _ = std::fs::rename(old, new);
    }
}

/// The portable version for Windows has a folder "Data" next to the program and
/// keeps everything in there, for example on a USB stick.
fn portable(program: &Path) -> Option<PathBuf> {
    let data = program.join("Data");
    data.is_dir().then(|| data.join("lights"))
}

/// The kinds of id the importers give, which tell where a type is from.
fn from_ofl(p: &Profile) -> bool {
    p.id.get_version_num() == 5
}

fn from_gdtf(p: &Profile) -> bool {
    p.id.get_version_num() == 8
}

impl Library {
    /// Files that cannot be read are left alone.
    pub fn open(dir: &Path) -> Library {
        let mut types: Vec<Arc<Profile>> = std::fs::read_dir(dir).into_iter().flatten().flatten()
            .filter(|f| f.path().extension().is_some_and(|e| e == "json"))
            .filter_map(|f| serde_json::from_slice(&std::fs::read(f.path()).ok()?).ok())
            .map(Arc::new).collect();
        sort(&mut types);
        Library { dir: Some(dir.into()), types: Arc::new(types) }
    }

    pub fn types(&self) -> Arc<Vec<Arc<Profile>>> {
        self.types.clone()
    }

    fn file(&self, id: Uuid) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join(format!("{id}.json")))
    }

    /// Returns how many were new. They are at hand even if saving fails.
    pub fn add(&mut self, new: Vec<Profile>) -> Result<usize, String> {
        let known = patch::generic();
        let mut types = (*self.types).clone();
        let mut saved = Ok(());
        let mut count = 0;
        for p in new {
            if known.iter().any(|k| k.id == p.id) || types.iter().any(|k| k.id == p.id) {
                continue;
            }
            // The maker's own file, picked by hand, beats the one from the
            // download, whichever came first.
            if from_ofl(&p) && types.iter().any(|k| from_gdtf(k) && (&k.name, &k.manufacturer) == (&p.name, &p.manufacturer)) {
                continue;
            }
            // A newer edition of the same light replaces the old one.
            let old: Vec<Uuid> = types.iter().filter(|k| (from_ofl(k) && from_ofl(&p) || from_gdtf(&p) && (from_ofl(k) || from_gdtf(k))) && (&k.name, &k.manufacturer) == (&p.name, &p.manufacturer)).map(|k| k.id).collect();
            if let Some(f) = self.file(p.id) {
                let write = || {
                    std::fs::create_dir_all(f.parent().unwrap_or(Path::new(".")))?;
                    let part = f.with_extension("part");
                    std::fs::write(&part, serde_json::to_vec(&p)?)?;
                    std::fs::rename(part, &f)?;
                    old.iter().filter_map(|id| self.file(*id)).try_for_each(std::fs::remove_file)
                };
                if let Err(e) = write() {
                    saved = Err(format!("the light types are not saved for next time: {e}"));
                }
            }
            types.retain(|k| !old.contains(&k.id));
            types.push(Arc::new(p));
            count += 1;
        }
        sort(&mut types);
        self.types = Arc::new(types);
        saved.map(|_| count)
    }

    /// Puts a changed light type in the place of the old one.
    pub fn replace(&mut self, new: Profile) -> Result<(), String> {
        Arc::make_mut(&mut self.types).retain(|p| p.id != new.id);
        self.add(vec![new]).map(drop)
    }

    pub fn remove(&mut self, id: Uuid) -> Result<(), String> {
        if let Some(f) = self.file(id).filter(|f| f.exists()) {
            std::fs::remove_file(f).map_err(|e| format!("cannot remove the light type: {e}"))?;
        }
        Arc::make_mut(&mut self.types).retain(|p| p.id != id);
        Ok(())
    }
}

fn sort(types: &mut [Arc<Profile>]) {
    types.sort_by_cached_key(|p| (p.manufacturer.to_lowercase(), p.name.to_lowercase(), p.id));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_name() {
        let base = std::env::temp_dir().join(format!("lichtpult-old-{}", Uuid::new_v4()));
        let (old, new) = (base.join("Lichtwerk"), base.join("Lichtpult"));
        std::fs::create_dir_all(old.join("lights")).unwrap();
        std::fs::write(old.join("last.json"), "1").unwrap();
        rename_old(&new);
        assert_eq!(std::fs::read(new.join("last.json")).unwrap(), b"1");
        assert!(new.join("lights").is_dir() && !old.exists());
        // What is there already stays.
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("last.json"), "2").unwrap();
        rename_old(&new);
        assert_eq!(std::fs::read(new.join("last.json")).unwrap(), b"1");
        assert!(old.exists());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn the_portable_version_keeps_its_things() {
        let dir = std::env::temp_dir().join(format!("lichtpult-portable-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(portable(&dir), None, "installed");
        std::fs::create_dir(dir.join("Data")).unwrap();
        assert_eq!(portable(&dir), Some(dir.join("Data").join("lights")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
