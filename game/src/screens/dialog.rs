//! The confirmation dialog (`layouts/dialog.json`): a question over whatever is on screen
//! with its one answer, which deletes or resets something, or Cancel. What each answer
//! does belongs to the screen that asked.

use super::{
    Game, Input,
    flow::{Intent, Overlay},
    widgets,
};

/// What a confirmation asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    DeleteSave(String),
    DeleteReplay(String),
    /// Clears a campaign's progress, by campaign id.
    ResetCampaign(String),
}

/// A question answered with its one answer (drawn as a danger) or Cancel.
pub struct Dialog {
    pub ask: Ask,
    pub title: String,
    pub body: String,
    pub confirm: String,
}

/// The dialog's actions (`dialog.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Cancel,
    Confirm,
}

impl Act {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "dialog.cancel" => Self::Cancel,
            "dialog.confirm" => Self::Confirm,
            _ => return None,
        })
    }
}

impl Game {
    pub(super) fn dialog_act(&mut self, act: Act, input: &Input<'_>) {
        if !input.clicked {
            return;
        }
        match act {
            Act::Cancel => {
                self.dialog = None;
                self.apply(Intent::Back);
            }
            Act::Confirm => {
                if let Some(dialog) = self.dialog.take() {
                    self.apply(Intent::Back);
                    self.answer(dialog.ask);
                }
            }
        }
    }

    pub(super) fn ask(&mut self, dialog: Dialog) {
        self.dialog = Some(dialog);
        self.apply(Intent::Show(Overlay::Confirm));
    }

    fn answer(&mut self, ask: Ask) {
        match ask {
            Ask::DeleteReplay(name) => self.delete_replay(&name),
            Ask::DeleteSave(id) => self.delete_save(&id),
            Ask::ResetCampaign(campaign) => self.reset_campaign(&campaign),
        }
    }

    pub(super) fn show_dialog(&mut self) {
        let Some(d) = &self.dialog else {
            return;
        };
        let ui = &mut self.host.ui;
        widgets::text(ui, "dialog/title", &d.title);
        widgets::text(ui, "dialog/body", &d.body);
        widgets::text(ui, "dialog/confirm", &d.confirm);
        // Every answer deletes or resets: it reads red on the ghost style.
        if let Some(n) = ui.find("dialog/confirm") {
            ui.set_color(n, Some(canopy_ui::Color::rgba(0x7f, 0x1d, 0x1d, 0xe0)));
        }
    }
}
