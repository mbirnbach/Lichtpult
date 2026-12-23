//! Finding presets in the palette, and the cues that use them.

use super::*;

#[derive(Default)]
pub struct Seek {
    text: String,
    pub unused: bool,
    /// Marked until something else is looked for.
    pub found: Option<Uuid>,
    /// Frames left to open its groups and scroll to it.
    scroll: u8,
}

impl Seek {
    /// Marks a preset in the palette and brings it into view.
    pub fn show(&mut self, id: Uuid) {
        *self = Seek { found: Some(id), scroll: 20, ..Seek::default() };
    }

    pub fn fresh(&self) -> Option<Uuid> {
        self.found.filter(|_| self.scroll > 0)
    }

    pub fn done(&mut self, ctx: &Context) {
        if self.scroll > 0 {
            self.scroll -= 1;
            ctx.request_repaint();
        } else if self.found.is_some() && ctx.input(|i| i.pointer.any_pressed()) {
            self.found = None;
        }
    }
}

/// Is one of these in here, at any depth?
pub fn holds(nodes: &[PaletteNode], ok: &dyn Fn(&Uuid) -> bool) -> bool {
    nodes.iter().any(|n| match n {
        PaletteNode::Preset(p) => ok(p),
        PaletteNode::Group { children, .. } => holds(children, ok),
    })
}

impl App {
    /// The search field above the palette. Gives the presets to show, or
    /// nothing if that is all of them.
    pub fn seek_bar(&mut self, ui: &mut Ui, show: &Show) -> Option<BTreeSet<Uuid>> {
        if show.presets.len() < 2 {
            return None;
        }
        ui.horizontal(|ui| {
            // As wide as the word beside it leaves room for, in any language.
            let word = WidgetText::from(t("Unused")).into_galley(ui, Some(TextWrapMode::Extend), f32::INFINITY, TextStyle::Button).size().x;
            let room = ui.available_width() - word - 2.0 * ui.spacing().button_padding.x - ui.spacing().item_spacing.x - 8.0;
            let r = ui.add(TextEdit::singleline(&mut self.seek.text).hint_text(t("Find a preset")).desired_width(room));
            r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t("Find a preset")));
            ui.toggle_value(&mut self.seek.unused, t("Unused")).on_hover_text(t("Only presets that are in no cue and no sequence"));
        });
        let text = self.seek.text.trim().to_lowercase();
        if text.is_empty() && !self.seek.unused {
            return None;
        }
        Some(show.presets.iter().filter(|(id, p)| p.name.to_lowercase().contains(&text) && (!self.seek.unused || show.preset_users(**id) == (0, 0))).map(|(id, _)| *id).collect())
    }

    /// Goes to a cue on its page and opens it for changes.
    pub fn show_cue(&mut self, page: usize, cue: Uuid) {
        self.flush();
        if self.live.page() != page {
            if let Some(p) = self.show.pages.get(page) {
                self.run(Command::Page { page: p.name.clone(), fade: None });
            }
        }
        self.tab = Tab::Live;
        self.select_cue(cue);
    }
}
