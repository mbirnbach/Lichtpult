//! Clips for Ableton Live, put where Live lists them by itself.

use super::*;
use lichtpult_core::{clips, midi::LIVE_TRIGGERS};
use lichtpult_live::midi::OWN_INPUT;
use std::{collections::BTreeMap, io, path::{Path, PathBuf}};

/// Where Live keeps what belongs to its user, if it was ever used here.
fn library() -> Option<PathBuf> {
    let home = std::env::home_dir()?;
    let at = home.join(if cfg!(windows) { "Documents" } else { "Music" }).join("Ableton").join("User Library");
    at.is_dir().then_some(at)
}

/// Writes all clips and takes away those we made before for cues that are gone.
/// Files of others stay.
fn write(to: &Path, files: &BTreeMap<(String, String), Vec<u8>>) -> io::Result<()> {
    for folder in to.read_dir().into_iter().flatten().flatten().filter(|f| f.file_type().is_ok_and(|t| t.is_dir())) {
        for f in folder.path().read_dir()?.flatten().map(|f| f.path()) {
            let midi = f.extension().is_some_and(|e| e == "mid") && f.metadata().is_ok_and(|m| m.is_file() && m.len() < 4096);
            if midi && clips::is_ours(&std::fs::read(&f)?) {
                std::fs::remove_file(f)?;
            }
        }
        // Works only if nothing is left in it.
        let _ = std::fs::remove_dir(folder.path());
    }
    for ((folder, name), content) in files {
        let at = to.join(folder);
        std::fs::create_dir_all(&at)?;
        let mut file = at.join(name);
        if file.exists() {
            file = at.join(format!("{} (Lichtpult).mid", name.trim_end_matches(".mid")));
        }
        std::fs::write(file, content)?;
    }
    Ok(())
}

impl App {
    pub fn clips(&mut self, ui: &mut Ui, made: usize) {
        ui.label(crate::theme::title(t("Clips for Ableton Live")));
        ui.label(RichText::new(t("One clip for each cue and page. Drag them into your set, and the lights follow the song.")).color(DIM));
        ui.horizontal(|ui| {
            if ui.button(if made == 0 { t("Make clips") } else { t("Update clips") }).clicked() {
                let to = library().or_else(|| rfd::FileDialog::new().set_title(t("Where should the clips go?")).pick_folder());
                if let Some(to) = to {
                    self.make_clips(&to);
                }
            }
            if let Some(to) = self.clips_at.clone() {
                if ui.button(t("Show folder")).clicked() {
                    if let Err(e) = take::open_file(&to) {
                        self.tell(tf!("The folder could not be opened: {e}"), true);
                    }
                }
            }
        });
        if made > 0 {
            ui.label(RichText::new(tf!("In Live they are under User Library > Lichtpult. Send their track to \"{OWN_INPUT}\", channel {LIVE_TRIGGERS}. Update them when you add cues.")).color(DIM));
        }
    }

    pub fn make_clips(&mut self, library: &Path) {
        if self.refuse() {
            return;
        }
        self.flush();
        let mut files = BTreeMap::new();
        let r = self.live.edit("Make clips for Ableton Live", |s| {
            files = clips::files(&s.make_clips());
            Ok(())
        });
        if r.is_err() {
            self.edited(r, "");
            return;
        }
        let to = library.join("Lichtpult").join(clips::file_name(&self.show.name));
        match write(&to, &files) {
            Ok(()) => {
                self.edited(r, &tf!("Made {} clips", files.len()));
                self.clips_at = Some(to);
            }
            Err(e) => {
                self.edited(r, "");
                self.tell(tf!("The clips could not be written: {e}"), true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_files_go() {
        let dir = std::env::temp_dir().join(format!("lichtpult-clips-{}", uuid::Uuid::new_v4()));
        let mut s = Show::default();
        s.add_page("One");
        let red = s.add_button(0, "Red", vec![], None).unwrap();
        write(&dir, &clips::files(&s.make_clips())).unwrap();
        assert!(dir.join("One/Red.mid").exists() && dir.join("Actions/Next cue.mid").exists());
        std::fs::write(dir.join("One/Mine.mid"), b"MThd mine").unwrap();
        std::fs::write(dir.join("One/Blue.mid"), b"MThd mine too").unwrap();
        s.remove_cues(&[red]).unwrap();
        s.add_button(0, "Blue", vec![], None).unwrap();
        write(&dir, &clips::files(&s.make_clips())).unwrap();
        assert!(!dir.join("One/Red.mid").exists() && dir.join("One/Mine.mid").exists());
        assert_eq!(std::fs::read(dir.join("One/Blue.mid")).unwrap(), b"MThd mine too");
        assert!(dir.join("One/Blue (Lichtpult).mid").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
