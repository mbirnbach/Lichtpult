//! Light types at hand for any show, kept as one file each.

use lichtwerk_core::{patch, Profile};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use uuid::Uuid;

#[derive(Default)]
pub struct Library {
    /// None keeps them until the program ends.
    dir: Option<PathBuf>,
    types: Arc<Vec<Arc<Profile>>>,
}

/// Where this computer keeps the light types. `LICHTWERK_LIGHTS` overrides it.
pub fn folder() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(dir) = var("LICHTWERK_LIGHTS") {
        return Some(dir);
    }
    let base = if cfg!(target_os = "macos") {
        var("HOME")?.join("Library/Application Support")
    } else if cfg!(windows) {
        var("APPDATA")?
    } else {
        var("XDG_DATA_HOME").or_else(|| Some(var("HOME")?.join(".local/share")))?
    };
    Some(base.join("Lichtwerk/lights"))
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
