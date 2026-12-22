//! The menu: in the system menu bar on macOS, in the window elsewhere.

use eframe::egui::{self, Key, Ui};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    NewShow, Open, Save, SaveAs, Quit,
    SelectAll, SelectNone, SameType, Copy, Paste, Group, Ungroup, SavePreset, Clear,
    Design, Live, Patch, MoreLights, HueLights, Monitor, ControlLog, Palette, Connections,
    Blackout, Freeze, Blind, DropBlind, Always,
    Lock, RemoveLock, FullScreen, LiveWindow, Split(usize), PreviewWindow, CloseWindow,
    TakePresets, UpdatePlan, WritePlan, PrintLights, LampsOn, LampsOff,
    Midi, Undo, Redo, NewCue, Duplicate, Delete, EditPage, NewPage,
}

/// Action, label, and shortcut with Cmd or Ctrl (true adds Shift).
type Item = (Action, &'static str, Option<(bool, Key)>);

pub const MENU: &[(&str, &[Item])] = &[
    ("File", &[
        (Action::NewShow, "New show", Some((true, Key::N))),
        (Action::Open, "Open…", Some((false, Key::O))),
        (Action::SaveAs, "Save as…", Some((true, Key::S))),
        (Action::Save, "Save", Some((false, Key::S))),
        (Action::TakePresets, "Take presets from another show…", None),
        (Action::UpdatePlan, "Update from a newer stage plan…", None),
        (Action::WritePlan, "Write a stage plan for other programs…", None),
        (Action::PrintLights, "Print the list of lights…", None),
        (Action::Connections, "Connections", Some((false, Key::Comma))),
        (Action::Midi, "MIDI and keys", Some((true, Key::M))),
        (Action::Lock, "Lock or unlock", None),
        (Action::RemoveLock, "Remove the password", None),
        (Action::Quit, "Quit", Some((false, Key::Q))),
    ]),
    ("Edit", &[
        (Action::Undo, "Undo", Some((false, Key::Z))),
        (Action::Redo, "Redo", Some((true, Key::Z))),
        (Action::Duplicate, "Duplicate", Some((true, Key::D))),
        (Action::Delete, "Delete", None),
        (Action::SelectAll, "Select all", Some((false, Key::A))),
        (Action::SelectNone, "Select none", None),
        (Action::SameType, "Select all lights of this type", Some((true, Key::A))),
        (Action::Copy, "Copy values of a light", None),
        (Action::Paste, "Paste values to lights", None),
    ]),
    ("Cues", &[
        (Action::EditPage, "Edit page on or off", Some((false, Key::E))),
        (Action::NewCue, "New button", Some((false, Key::N))),
        (Action::NewPage, "New page", None),
    ]),
    ("Lights", &[
        (Action::SavePreset, "Save as preset…", Some((false, Key::P))),
        (Action::Group, "Group lights", Some((false, Key::G))),
        (Action::Ungroup, "Ungroup lights", Some((true, Key::G))),
        (Action::Clear, "Clear values set by hand", Some((false, Key::Backspace))),
        (Action::Blackout, "Blackout on or off", None),
        (Action::Freeze, "Freeze on or off", None),
        (Action::Blind, "Try out without the lights", Some((false, Key::B))),
        (Action::DropBlind, "Drop what was tried out", None),
        (Action::LampsOn, "Lamps on", None),
        (Action::LampsOff, "Lamps off", None),
        (Action::MoreLights, "Get more lights…", None),
        (Action::HueLights, "Philips Hue lights…", None),
    ]),
    ("View", &[
        (Action::Design, "Design", Some((false, Key::D))),
        (Action::Live, "Live", Some((false, Key::L))),
        (Action::Patch, "Patch", Some((false, Key::T))),
        (Action::Palette, "Show or hide palette", None),
        (Action::LiveWindow, "New window with a Live page", Some((true, Key::L))),
        (Action::Split(1), "One Live page", None),
        (Action::Split(2), "Two Live pages side by side", None),
        (Action::Split(3), "Three Live pages side by side", None),
        (Action::Split(4), "Four Live pages side by side", None),
        (Action::PreviewWindow, "Preview in a window of its own", None),
        (Action::CloseWindow, "Close this window", Some((false, Key::W))),
        (Action::FullScreen, "Full screen on or off", Some((false, Key::F))),
        (Action::Monitor, "DMX monitor", None),
        (Action::ControlLog, "Control log", None),
        (Action::Always, "Always bring back what was on, yes or no", None),
    ]),
];

pub fn show(ui: &mut Ui) -> Option<Action> {
    let mut hit = None;
    for (name, items) in MENU {
        ui.menu_button(*name, |ui| {
            for (a, label, key) in *items {
                let mut b = egui::Button::new(*label);
                if let Some((shift, key)) = key {
                    let m = if *shift { egui::Modifiers::COMMAND | egui::Modifiers::SHIFT } else { egui::Modifiers::COMMAND };
                    b = b.shortcut_text(ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(m, *key)));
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
            Key::D => Code::KeyD, Key::B => Code::KeyB, Key::G => Code::KeyG, Key::F => Code::KeyF, Key::L => Code::KeyL, Key::W => Code::KeyW, Key::Comma => Code::Comma, Key::Backspace => Code::Backspace,
            _ => return None,
        });
        let item = |(a, label, key): &Item| {
            let key = key.and_then(|(shift, k)| {
                let m = if shift { Modifiers::SUPER | Modifiers::SHIFT } else { Modifiers::SUPER };
                Some(Accelerator::new(Some(m), code(k)?))
            });
            MenuItem::with_id(format!("{a:?}"), label, true, key)
        };
        let bar = Menu::new();
        // The first menu carries the app's name.
        let own = Submenu::new("Lichtwerk", true);
        bar.append(&own).ok()?;
        own.append_items(&[&PredefinedMenuItem::hide(None), &PredefinedMenuItem::hide_others(None), &PredefinedMenuItem::separator()]).ok()?;
        for (name, items) in MENU {
            let sub = Submenu::new(name, true);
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
