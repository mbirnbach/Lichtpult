//! Locking the window against slips and curious hands. This is no safe: who
//! can delete the file on the disk can also take the lock away.

use super::*;
use crate::finger::{Ask, Asker};
use lichtwerk_live::Guard;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const ROUNDS: u32 = if cfg!(debug_assertions) { 1_000 } else { 200_000 };

/// As kept on the disk.
#[derive(Clone, Serialize, Deserialize)]
struct Kept {
    salt: String,
    rounds: u32,
    hash: String,
    #[serde(default)]
    hint: String,
    /// Only the Live page can be used.
    #[serde(default)]
    live_only: bool,
    /// Touch ID or a watch opens it too.
    #[serde(default)]
    finger: bool,
}

/// PBKDF2 with HMAC-SHA-256, one block, as hexadecimal digits.
fn hash(password: &str, salt: &str, rounds: u32) -> String {
    let mut key = [0u8; 64];
    let p = password.as_bytes();
    if p.len() > 64 { key[..32].copy_from_slice(&Sha256::digest(p)) } else { key[..p.len()].copy_from_slice(p) }
    let start = |pad: u8| Sha256::new_with_prefix(key.map(|b| b ^ pad));
    let (inner, outer) = (start(0x36), start(0x5c));
    let mac = |m: &[u8]| -> [u8; 32] { outer.clone().chain_update(inner.clone().chain_update(m).finalize()).finalize().into() };
    let mut u = mac(&[salt.as_bytes(), &[0, 0, 0, 1]].concat());
    let mut out = u;
    for _ in 1..rounds {
        u = mac(&u);
        out.iter_mut().zip(u).for_each(|(o, u)| *o ^= u);
    }
    out.iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Kind { Set, Unlock, Remove }

struct Dialog {
    kind: Kind,
    password: String,
    again: String,
    hint: String,
    live_only: bool,
    finger: bool,
    ask: Option<Ask>,
    /// Asked for a finger straight away?
    asked: bool,
    wrong: u32,
    problem: String,
}

#[derive(Default)]
pub struct Lock {
    /// None forgets the password when the app closes.
    file: Option<PathBuf>,
    kept: Option<Kept>,
    dialog: Option<Dialog>,
    /// If this computer has Touch ID or a watch at hand.
    asker: Option<Asker>,
}

impl App {
    pub fn asks_finger(&mut self, asker: Option<Asker>) {
        self.lock.asker = asker;
    }

    /// With a password set, the app starts locked.
    pub fn guarded_by(&mut self, file: Option<PathBuf>) {
        self.lock.kept = file.as_ref().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok());
        self.lock.file = file;
        if self.lock.kept.is_some() {
            self.lock_now();
        }
    }

    pub fn is_locked(&self) -> bool {
        self.live.guard() != Guard::Open
    }

    pub fn live_only(&self) -> bool {
        self.live.guard() == Guard::LiveOnly
    }

    pub fn asks_password(&self) -> bool {
        self.lock.dialog.is_some()
    }

    /// Says so if something cannot be done now.
    pub fn refuse(&mut self) -> bool {
        if self.is_locked() {
            self.tell(t("Locked. Click Unlock first.").into(), true);
        }
        self.is_locked()
    }

    fn lock_now(&mut self) {
        // What is being typed still counts.
        self.set_editing(false);
        self.close_studio();
        self.hue.open = false;
        self.assistant.lock();
        (self.settings_open, self.midi_open, self.more.open, self.learning, self.spread, self.naming) = (false, false, false, None, None, None);
        self.midi.learn(false);
        let live_only = self.lock.kept.as_ref().is_some_and(|k| k.live_only);
        self.live.set_guard(if live_only { Guard::LiveOnly } else { Guard::NoEdits });
        if live_only || self.tab == Tab::Patch {
            self.tab = Tab::Live;
        }
        self.selected.clear();
        self.live.select(vec![]);
    }

    fn keep_lock(&mut self, kept: Option<Kept>) {
        let done = match (&self.lock.file, &kept) {
            (None, _) => Ok(()),
            (Some(f), Some(k)) => f.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(f, serde_json::to_vec(k).unwrap_or_default())),
            (Some(f), None) if f.exists() => std::fs::remove_file(f),
            _ => Ok(()),
        };
        self.lock.kept = kept;
        if let Err(e) = done {
            self.tell(tf!("The password holds only until the app closes: {e}"), true);
        }
    }

    pub fn toggle_lock(&mut self) {
        let kind = if self.is_locked() { Kind::Unlock } else { Kind::Set };
        match (&self.lock.kept, kind) {
            (Some(_), Kind::Set) => self.lock_now(),
            (Some(k), _) if k.hash == hash("", &k.salt, k.rounds) => {
                // Without a password it only guards against slips.
                self.keep_lock(None);
                self.live.set_guard(Guard::Open);
            }
            _ => self.open_lock(kind),
        }
    }

    pub fn remove_lock(&mut self) {
        match (&self.lock.kept, self.is_locked()) {
            (None, _) => self.tell(t("There is no password to remove").into(), false),
            (Some(_), true) => self.open_lock(Kind::Remove),
            (Some(_), false) => {
                self.keep_lock(None);
                self.tell(t("Password removed").into(), false);
            }
        }
    }

    fn open_lock(&mut self, kind: Kind) {
        self.lock.dialog = Some(Dialog {
            kind, password: String::new(), again: String::new(), hint: String::new(), live_only: false,
            finger: self.lock.asker.is_some(), ask: None, asked: kind == Kind::Set, wrong: 0, problem: String::new(),
        });
    }

    fn finger(&self) -> Option<Asker> {
        self.lock.asker.filter(|_| self.lock.kept.as_ref().is_some_and(|k| k.finger))
    }

    fn let_in(&mut self, kind: Kind) {
        self.live.set_guard(Guard::Open);
        if kind == Kind::Remove {
            self.keep_lock(None);
        }
    }

    pub fn lock_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.lock.dialog.take() else { return };
        let (mut go, mut cancel, mut ask) = (false, false, !std::mem::replace(&mut d.asked, true));
        match d.ask.as_ref().map(|a| a.answer.try_recv()) {
            Some(Ok(true)) => return self.let_in(d.kind),
            Some(Ok(false) | Err(std::sync::mpsc::TryRecvError::Disconnected)) => d.ask = None,
            _ => {}
        }
        let r = crate::theme::modal(Id::unique("lock")).show(ctx, |ui| {
            ui.set_width(330.0);
            let secret = |ui: &mut Ui, label: &str, text: &mut String| {
                let r = ui.add(TextEdit::singleline(text).password(true).hint_text(label).desired_width(f32::INFINITY));
                r.widget_info(|| WidgetInfo::labeled(Role::PasswordInput, true, label));
                r
            };
            let enter = |ui: &Ui, r: &Response| r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if d.kind == Kind::Set {
                ui.label(crate::theme::title(t("Lock Lichtwerk")));
                ui.label(RichText::new(t("Cues can still be played, but nobody can change the show until it is unlocked.")).color(DIM));
                secret(ui, t("Password (can be left empty)"), &mut d.password);
                let again = secret(ui, t("The same password again"), &mut d.again);
                go |= enter(ui, &again);
                edit::field(ui, t("Hint, in case you forget it"), &mut d.hint);
                ui.checkbox(&mut d.live_only, t("Allow only the Live page")).on_hover_text(t("Also locks the Design tab and the palette, so only the buttons you made can be used"));
                if self.lock.asker.is_some() {
                    ui.checkbox(&mut d.finger, t("Also unlock with Touch ID or Apple Watch"));
                }
            } else {
                ui.label(crate::theme::title(if d.kind == Kind::Unlock { t("Unlock Lichtwerk") } else { t("Remove the password") }));
                let r = secret(ui, t("Password"), &mut d.password);
                go |= enter(ui, &r);
                if !go && d.password.is_empty() {
                    r.request_focus();
                }
                let hint = self.lock.kept.as_ref().map_or("", |k| k.hint.as_str());
                if d.wrong >= 3 && !hint.is_empty() {
                    ui.label(tf!("Hint: {hint}"));
                }
            }
            if !d.problem.is_empty() {
                ui.label(RichText::new(&d.problem).color(ALERT));
            }
            ui.horizontal(|ui| {
                go |= ui.button(match d.kind { Kind::Set => t("Lock now"), Kind::Unlock => t("Unlock now"), Kind::Remove => t("Remove") }).clicked();
                cancel = ui.button(t("Cancel")).clicked();
                if d.kind != Kind::Set && self.finger().is_some() {
                    ask |= ui.add_enabled(d.ask.is_none(), egui::Button::new(t("Use Touch ID or Apple Watch"))).clicked();
                }
            });
        });
        if let Some(asker) = self.finger().filter(|_| ask) {
            let ctx = ctx.clone();
            d.ask = asker(Box::new(move || ctx.request_repaint()));
            if d.ask.is_none() {
                d.problem = t("That does not work right now. Please type the password.").into();
            }
        }
        if go && self.answer(&mut d) || cancel || r.should_close() {
            return;
        }
        self.lock.dialog = Some(d);
    }

    /// Is the dialog done?
    fn answer(&mut self, d: &mut Dialog) -> bool {
        if d.kind == Kind::Set {
            if d.password != d.again {
                d.problem = t("The two passwords are not the same.").into();
                return false;
            }
            let finger = d.finger && self.lock.asker.is_some() && !d.password.is_empty();
            let salt = Uuid::new_v4().to_string();
            let hash = hash(&d.password, &salt, ROUNDS);
            self.keep_lock(Some(Kept { salt, rounds: ROUNDS, hash, hint: d.hint.trim().into(), live_only: d.live_only, finger }));
            self.lock_now();
            return true;
        }
        let right = self.lock.kept.as_ref().is_none_or(|k| hash(&d.password, &k.salt, k.rounds) == k.hash);
        if !right {
            d.wrong += 1;
            d.password.clear();
            d.problem = t("That is not the password.").into();
            return false;
        }
        self.let_in(d.kind);
        true
    }
}

#[cfg(test)]
#[test]
fn known_hashes() {
    // The published test values for this method.
    assert_eq!(hash("password", "salt", 1), "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b");
    assert_eq!(hash("password", "salt", 2), "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43");
    assert_ne!(hash(&"x".repeat(65), "salt", 1), hash(&"x".repeat(64), "salt", 1));
}
