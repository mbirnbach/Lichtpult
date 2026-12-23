//! The menu: in the system menu bar on macOS, in the window elsewhere.

use crate::lang::{self, k, t, Lang};
use eframe::egui::{self, Key, Ui};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    NewShow, Open, Save, SaveAs, Quit,
    SelectAll, SelectNone, SameType, Copy, Paste, Group, Ungroup, SavePreset, Clear,
    Design, Live, Patch, MoreLights, HueLights, Monitor, ControlLog, Palette, Assistant, Connections,
    Blackout, Freeze, Blind, DropBlind, Always,
    Lock, RemoveLock, FullScreen, LiveWindow, Split(usize), PreviewWindow, CloseWindow,
    Language(Option<Lang>), TakePresets, UpdatePlan, WritePlan, PrintLights, LampsOn, LampsOff,
    Midi, Undo, Redo, NewCue, Duplicate, Delete, EditPage, NewPage,
}

/// Action, label, and shortcut with Cmd or Ctrl (true adds Shift).
type Item = (Action, &'static str, Option<(bool, Key)>);

pub const MENU: &[(&str, &[Item])] = &[
    (k("File"), &[
        (Action::NewShow, k("New show"), Some((true, Key::N))),
        (Action::Open, k("Open…"), Some((false, Key::O))),
        (Action::SaveAs, k("Save as…"), Some((true, Key::S))),
        (Action::Save, k("Save"), Some((false, Key::S))),
        (Action::TakePresets, k("Take presets from another show…"), None),
        (Action::UpdatePlan, k("Update from a newer stage plan…"), None),
        (Action::WritePlan, k("Write a stage plan for other programs…"), None),
        (Action::PrintLights, k("Print the list of lights…"), None),
        (Action::Connections, k("Connections"), Some((false, Key::Comma))),
        (Action::Midi, k("MIDI and keys"), Some((true, Key::M))),
        (Action::Lock, k("Lock or unlock"), None),
        (Action::RemoveLock, k("Remove the password"), None),
        (Action::Quit, k("Quit"), Some((false, Key::Q))),
    ]),
    (k("Edit"), &[
        (Action::Undo, k("Undo"), Some((false, Key::Z))),
        (Action::Redo, k("Redo"), Some((true, Key::Z))),
        (Action::Duplicate, k("Duplicate"), Some((true, Key::D))),
        (Action::Delete, k("Delete"), None),
        (Action::SelectAll, k("Select all"), Some((false, Key::A))),
        (Action::SelectNone, k("Select none"), None),
        (Action::SameType, k("Select all lights of this type"), Some((true, Key::A))),
        (Action::Copy, k("Copy values of a light"), None),
        (Action::Paste, k("Paste values to lights"), None),
    ]),
    (k("Cues"), &[
        (Action::EditPage, k("Edit page on or off"), Some((false, Key::E))),
        (Action::NewCue, k("New button"), Some((false, Key::N))),
        (Action::NewPage, k("New page"), None),
    ]),
    (k("Lights"), &[
        (Action::SavePreset, k("Save as preset…"), Some((false, Key::P))),
        (Action::Group, k("Group lights"), Some((false, Key::G))),
        (Action::Ungroup, k("Ungroup lights"), Some((true, Key::G))),
        (Action::Clear, k("Clear values set by hand"), Some((false, Key::Backspace))),
        (Action::Blackout, k("Blackout on or off"), None),
        (Action::Freeze, k("Freeze on or off"), None),
        (Action::Blind, k("Try out without the lights"), Some((false, Key::B))),
        (Action::DropBlind, k("Drop what was tried out"), None),
        (Action::LampsOn, k("Lamps on"), None),
        (Action::LampsOff, k("Lamps off"), None),
        (Action::MoreLights, k("Get more lights…"), None),
        (Action::HueLights, k("Philips Hue lights…"), None),
    ]),
    (k("View"), &[
        (Action::Design, k("Design"), Some((false, Key::D))),
        (Action::Live, k("Live"), Some((false, Key::L))),
        (Action::Patch, k("Patch"), Some((false, Key::T))),
        (Action::Palette, k("Show or hide palette"), None),
        (Action::Assistant, k("Show or hide the assistant"), Some((false, Key::I))),
        (Action::LiveWindow, k("New window with a Live page"), Some((true, Key::L))),
        (Action::Split(1), k("One Live page"), None),
        (Action::Split(2), k("Two Live pages side by side"), None),
        (Action::Split(3), k("Three Live pages side by side"), None),
        (Action::Split(4), k("Four Live pages side by side"), None),
        (Action::PreviewWindow, k("Preview in a window of its own"), None),
        (Action::CloseWindow, k("Close this window"), Some((false, Key::W))),
        (Action::FullScreen, k("Full screen on or off"), Some((false, Key::F))),
        (Action::Monitor, k("DMX monitor"), None),
        (Action::ControlLog, k("Control log"), None),
        (Action::Always, k("Always bring back what was on, yes or no"), None),
        (Action::Language(None), k("Language of this computer"), None),
        // Everyone finds their own language.
        (Action::Language(Some(Lang::German)), "Deutsch", None),
        (Action::Language(Some(Lang::English)), "English", None),
    ]),
];

pub fn show(ui: &mut Ui) -> Option<Action> {
    let mut hit = None;
    for (name, items) in MENU {
        ui.menu_button(t(name), |ui| {
            for (a, label, key) in *items {
                let mut b = egui::Button::new(t(label));
                if let Some((shift, key)) = key {
                    let m = if *shift { egui::Modifiers::COMMAND | egui::Modifiers::SHIFT } else { egui::Modifiers::COMMAND };
                    b = b.shortcut_text(keyboard(ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(m, *key))));
                }
                if ui.add(b).clicked() {
                    hit = Some(*a);
                }
            }
        });
    }
    hit
}

#[cfg(target_os = "macos")]
pub struct Bar(#[allow(dead_code)] muda::Menu);

#[cfg(target_os = "macos")]
impl Bar {
    /// Needs the app to be running already.
    pub fn install() -> Option<Bar> {
        use muda::{accelerator::{Accelerator, Code, Modifiers}, Menu, MenuItem, PredefinedMenuItem, Submenu};
        let code = |k: Key| Some(match k {
            Key::O => Code::KeyO, Key::S => Code::KeyS, Key::Q => Code::KeyQ, Key::A => Code::KeyA, Key::P => Code::KeyP,
            Key::Z => Code::KeyZ, Key::M => Code::KeyM, Key::T => Code::KeyT, Key::E => Code::KeyE, Key::N => Code::KeyN,
            Key::D => Code::KeyD, Key::B => Code::KeyB, Key::G => Code::KeyG, Key::F => Code::KeyF, Key::L => Code::KeyL, Key::I => Code::KeyI, Key::W => Code::KeyW, Key::Comma => Code::Comma, Key::Backspace => Code::Backspace,
            _ => return None,
        });
        let item = |(a, label, key): &Item| {
            let key = key.and_then(|(shift, k)| {
                let m = if shift { Modifiers::SUPER | Modifiers::SHIFT } else { Modifiers::SUPER };
                Some(Accelerator::new(Some(m), code(k)?))
            });
            MenuItem::with_id(format!("{a:?}"), t(label), true, key)
        };
        let bar = Menu::new();
        // The first menu carries the app's name.
        let own = Submenu::new("Lichtwerk", true);
        bar.append(&own).ok()?;
        own.append_items(&[&PredefinedMenuItem::hide(Some(t("Hide Lichtwerk"))), &PredefinedMenuItem::hide_others(Some(t("Hide others"))), &PredefinedMenuItem::separator()]).ok()?;
        for (name, items) in MENU {
            let sub = Submenu::new(t(name), true);
            for i in *items {
                // macOS keeps Quit in the app's own menu.
                if i.0 == Action::Quit { own.append(&item(i)) } else { sub.append(&item(i)) }.ok()?;
            }
            bar.append(&sub).ok()?;
        }
        bar.init_for_nsapp();
        Some(Bar(bar))
    }

    pub fn chosen(&self) -> Option<Action> {
        let id = muda::MenuEvent::receiver().try_recv().ok()?.id;
        MENU.iter().flat_map(|m| m.1).map(|i| i.0).find(|a| id.0 == format!("{a:?}"))
    }
}

#[cfg(not(target_os = "macos"))]
pub struct Bar;

#[cfg(not(target_os = "macos"))]
impl Bar {
    pub fn install() -> Option<Bar> {
        None
    }

    pub fn chosen(&self) -> Option<Action> {
        None
    }
}

/// The names of keys as they stand on a German keyboard. Macs show signs instead of words.
fn keyboard(shortcut: String) -> String {
    if lang::now() == Lang::English {
        return shortcut;
    }
    shortcut.split('+').map(|k| match k {
        "Ctrl" => "Strg",
        "Shift" => "Umschalt",
        "Delete" => "Entf",
        "Backspace" => "Rücktaste",
        "Space" => "Leertaste",
        k => k,
    }).collect::<Vec<_>>().join("+")
}

#[test]
fn german_keyboards() {
    assert_eq!(keyboard("Ctrl+Shift+Z".into()), "Ctrl+Shift+Z");
    lang::speak(Lang::German);
    assert_eq!(keyboard("Ctrl+Shift+Z".into()), "Strg+Umschalt+Z");
    assert_eq!(keyboard("⇧⌘Z".into()), "⇧⌘Z");
}
