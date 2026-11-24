//! The feedback form (`layouts/feedback.json`, D59): over the main menu or the game menu.
//! It previews the screenshot taken as it opened, takes a category and a description
//! (required), and shows the report going out: sending, sent, or saved for later. From a
//! match the report carries the match's replay and a save of the moment. Building,
//! keeping and sending reports is `crate::feedback`'s.

use super::{
    Game, Input,
    flow::{Intent, Overlay},
    in_match::MatchKind,
    ui_host::UiHost,
    widgets,
};
use crate::feedback::{
    Attachments, Category, Courier, Delivery, Place,
    grab::{Grab, Shot},
};
use crate::saves;
use canopy_render::Gpu;
use canopy_ui::{ActionKind, ImageKey, Ui};
use std::path::Path;

/// Where the form is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Editing,
    /// The report `report` is on its way.
    Sending { report: String },
    /// The server took it.
    Sent { id: String },
    /// It waits in the outbox to be sent later.
    Queued,
}

/// The screenshot as the form knows it.
#[derive(Debug, Clone, Default)]
enum Screenshot {
    #[default]
    Taking,
    Ready {
        shot: Box<Shot>,
        thumb: Option<ImageKey>,
    },
    /// None could be taken; the report goes without one.
    Missing,
}

/// The match's files for the report (D60), made on a worker thread as the form opens.
#[derive(Debug, Default)]
enum Files {
    #[default]
    None,
    Preparing(std::sync::mpsc::Receiver<Attachments>),
    Ready(Attachments),
}

#[derive(Debug, Default)]
pub struct FeedbackForm {
    files: Files,
    pub category: Category,
    pub description: String,
    pub place: Place,
    pub phase: Phase,
    screenshot: Screenshot,
    /// A problem to show above the buttons (a refused report).
    pub status: String,
    /// The description field takes the keyboard once the form shows.
    focus: bool,
    /// Thumbnails get names of their own (a bound image name keeps its first image).
    shots: u32,
}

impl FeedbackForm {
    /// A fresh form for a report from `place`; the screenshot is on its way. The
    /// description and category of an unsent report stay.
    pub fn open(&mut self, place: Place) {
        if !matches!(self.phase, Phase::Editing) {
            self.description.clear();
            self.category = Category::default();
        }
        self.place = place;
        self.phase = Phase::Editing;
        self.screenshot = Screenshot::Taking;
        self.files = Files::None;
        self.status.clear();
        self.focus = true;
    }

    /// The screenshot arrived (or failed); its thumbnail is bound in `host`.
    pub fn screenshot(&mut self, host: &mut UiHost, gpu: &Gpu, result: Result<Shot, String>) {
        self.screenshot = match result {
            Ok(shot) => {
                self.shots += 1;
                let t = &shot.thumb;
                let thumb = host.rgba_image(
                    gpu,
                    &format!("feedback-shot-{}", self.shots),
                    t.width,
                    t.height,
                    &t.rgba,
                );
                Screenshot::Ready {
                    shot: Box::new(shot),
                    thumb,
                }
            }
            Err(error) => {
                tracing::warn!(%error, "no feedback screenshot");
                Screenshot::Missing
            }
        };
    }

    /// Makes the match's files for the report with `make`, on a worker thread.
    pub fn prepare_files(&mut self, make: impl FnOnce() -> Attachments + Send + 'static) {
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("feedback-files".into())
            .spawn(move || {
                let _ = tx.send(make().within_limits());
            });
        self.files = match spawned {
            Ok(_) => Files::Preparing(rx),
            Err(error) => {
                tracing::warn!(%error, "the match's files are not attached");
                Files::None
            }
        };
    }

    /// Takes the match's files once made.
    pub fn poll_files(&mut self) {
        if let Files::Preparing(rx) = &self.files {
            match rx.try_recv() {
                Ok(files) => self.files = Files::Ready(files),
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.files = Files::None,
            }
        }
    }

    /// Whether the match's files are made (or none are coming).
    #[cfg(feature = "dev-tools")]
    pub fn files_ready(&self) -> bool {
        !matches!(self.files, Files::Preparing(_))
    }

    /// The match's files to send (none until made).
    pub fn files(&self) -> Attachments {
        match &self.files {
            Files::Ready(files) => files.clone(),
            _ => Attachments::default(),
        }
    }

    /// The encoded screenshot, once taken.
    pub fn shot(&self) -> Option<&Shot> {
        match &self.screenshot {
            Screenshot::Ready { shot, .. } => Some(shot),
            _ => None,
        }
    }

    /// Whether Submit is offered: a description, and the screenshot taken (or given up).
    pub fn can_submit(&self) -> bool {
        self.phase == Phase::Editing
            && crate::feedback::description_ok(&self.description)
            && !matches!(self.screenshot, Screenshot::Taking)
            && !matches!(self.files, Files::Preparing(_))
    }

    /// A report went out (`report` is its id).
    pub fn sending(&mut self, report: String) {
        self.phase = Phase::Sending { report };
        self.status.clear();
    }

    /// What became of a report; only the form's own changes it.
    pub fn delivered(&mut self, delivery: &Delivery) {
        let Phase::Sending { report: ours } = &self.phase else {
            return;
        };
        match delivery {
            Delivery::Sent { report, id } if report == ours => {
                self.phase = Phase::Sent { id: id.clone() };
            }
            Delivery::Queued { report } if report == ours => self.phase = Phase::Queued,
            Delivery::Refused { report, message } if report == ours => {
                self.phase = Phase::Editing;
                self.status = tr!("feedback.refused", message = message.as_str());
            }
            _ => {}
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let editing = self.phase == Phase::Editing;
        widgets::visible(ui, "feedback/form", editing);
        widgets::visible(ui, "feedback/done", !editing);
        let (shot_label, note) = match &self.screenshot {
            Screenshot::Taking | Screenshot::Ready { .. } => {
                (self.place.shot_label(), tr!("feedback.shot-note"))
            }
            Screenshot::Missing => (
                tr!("feedback.no-screenshot"),
                tr!("feedback.no-screenshot-note"),
            ),
        };
        widgets::text(ui, "feedback/form/shot-label", &shot_label);
        widgets::text(ui, "feedback/form/shot-note", &note);
        let attached = match &self.files {
            Files::None => String::new(),
            Files::Preparing(_) => tr!("feedback.attaching"),
            Files::Ready(files) => match (&files.replay, &files.save) {
                (Some(_), Some(_)) => tr!("feedback.replay-and-save"),
                (Some(_), None) => tr!("feedback.replay-attached"),
                (None, Some(_)) => tr!("feedback.save-attached"),
                (None, None) => String::new(),
            },
        };
        widgets::text(ui, "feedback/form/files-note", &attached);
        widgets::visible(ui, "feedback/form/files-note", !attached.is_empty());
        let thumb = match &self.screenshot {
            Screenshot::Ready { thumb, .. } => *thumb,
            _ => None,
        };
        if let Some(node) = widgets::find(ui, "feedback/form/thumb") {
            ui.set_image(node, thumb);
        }
        widgets::visible(ui, "feedback/form/thumb", thumb.is_some());
        widgets::visible(
            ui,
            "feedback/form/taking",
            matches!(self.screenshot, Screenshot::Taking),
        );
        widgets::enabled(ui, "feedback/form/submit", self.can_submit());
        widgets::text(ui, "feedback/form/status", &self.status);
        widgets::visible(ui, "feedback/form/status", !self.status.is_empty());
        let (title, body) = match &self.phase {
            Phase::Editing => (String::new(), String::new()),
            Phase::Sending { .. } => (tr!("feedback.sending"), tr!("feedback.sending-body")),
            Phase::Sent { id } => (
                tr!("feedback.thank-you"),
                tr!("feedback.sent", id = id.as_str()),
            ),
            Phase::Queued => (tr!("feedback.saved-for-later"), tr!("feedback.queued-body")),
        };
        widgets::text(ui, "feedback/done/done-title", &title);
        widgets::text(ui, "feedback/done/done-body", &body);
        if editing && self.focus {
            self.focus = false;
            let field = ui.find("feedback/form/description");
            ui.focus(field);
        }
    }

    /// Puts the form's values into its fields (when it opens).
    pub fn fill(&self, ui: &mut Ui) {
        widgets::text(ui, "feedback/form/description", &self.description);
        if let Some(node) = widgets::find(ui, "feedback/form/category") {
            let i = Category::ALL
                .iter()
                .position(|c| *c == self.category)
                .unwrap_or(0);
            ui.set_selected(node, i);
        }
    }
}

// --- The feedback flow ---------------------------------------------------------------

/// The form, its screenshot and the reports going out.
pub struct Feedback {
    pub form: FeedbackForm,
    pub grab: Grab,
    courier: Courier,
    /// Where reports go instead of the multiplayer server (captures).
    pub server: Option<String>,
}

impl Feedback {
    /// The reports waiting in the user folder `user` go out from here.
    pub fn new(user: &Path) -> Self {
        Self {
            form: FeedbackForm::default(),
            grab: Grab::default(),
            courier: Courier::new(user),
            server: None,
        }
    }
}

/// The feedback form's actions (`fb.*`; it opens from the menus' own).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Category,
    Description,
    Submit,
    /// Cancel, or Close once sent.
    Close,
}

impl Act {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "fb.category" => Self::Category,
            "fb.description" => Self::Description,
            "fb.submit" => Self::Submit,
            "fb.cancel" | "fb.close" => Self::Close,
            _ => return None,
        })
    }
}

impl Game {
    pub(super) fn feedback_act(&mut self, act: Act, input: &Input<'_>, gpu: &Gpu) {
        let form = &mut self.feedback.form;
        match act {
            Act::Category => {
                if let Some(&category) = input.selected.and_then(|i| Category::ALL.get(i)) {
                    form.category = category;
                }
            }
            Act::Description => match &input.action.kind {
                ActionKind::TextChanged(text) => form.description = text.clone(),
                ActionKind::Submitted(text) => {
                    form.description = text.clone();
                    self.submit_feedback(gpu);
                }
                _ => {}
            },
            Act::Submit if input.clicked => self.submit_feedback(gpu),
            Act::Close if input.clicked => self.close_feedback(),
            Act::Submit | Act::Close => {}
        }
    }

    /// Opens the feedback form; the frame drawn next, without it, is its screenshot.
    pub(super) fn open_feedback(&mut self) {
        let place = match (&self.playing, self.flow.in_match()) {
            (Some(playing), true) => Place {
                in_match: true,
                map: Some(playing.map_id.clone()),
                mode: Some(match playing.kind {
                    MatchKind::Skirmish => "skirmish",
                    MatchKind::Campaign => "campaign",
                    MatchKind::Multiplayer => "multiplayer",
                    MatchKind::Replay => "replay",
                }),
                tick: playing.newest().map(|s| s.view.tick),
            },
            _ => Place::default(),
        };
        self.apply(Intent::Show(Overlay::Feedback));
        if self.flow.top() != Some(Overlay::Feedback) {
            return;
        }
        self.feedback.form.open(place);
        self.feedback.form.fill(&mut self.host.ui);
        self.feedback.grab.request();
        self.attach_match_files();
    }

    /// From inside a match, the report carries the replay of the match so far and a save
    /// of this moment (D60); watching a replay, the replay itself. Encoded on a worker
    /// thread; the form waits for them as for the screenshot.
    pub(super) fn attach_match_files(&mut self) {
        let Some(playing) = self.playing.as_ref().filter(|_| self.flow.in_match()) else {
            return;
        };
        if let Some(watching) = &playing.watching {
            let path = watching.path.clone();
            let name = format!("{}.{}", watching.name, crate::replay::format::EXTENSION);
            self.feedback
                .form
                .prepare_files(move || crate::feedback::Attachments {
                    replay: std::fs::read(&path).ok().map(|bytes| (name, bytes)),
                    save: None,
                });
            return;
        }
        let result = if playing.outcome.is_some() || self.match_menu.surrendered {
            playing.verdict(self.match_menu.surrendered)
        } else {
            crate::replay::format::Verdict::InProgress
        };
        let replay = playing.replay(result);
        let save = playing.kind.save_mode().and_then(|mode| {
            let body = playing.save()?;
            let meta = saves::SaveMeta {
                format: saves::FORMAT.into(),
                version: saves::VERSION,
                id: "feedback".into(),
                name: format!("{} for feedback", playing.map_name),
                saved_at: saves::now_ms(),
                mode,
                map_name: playing.map_name.clone(),
                identity: playing.identity.clone(),
                player: playing.me,
                tick: body.world.state.tick,
            };
            Some((meta, body))
        });
        self.feedback.form.prepare_files(move || {
            let replay = replay.and_then(|r| {
                let name = format!(
                    "{}.{}",
                    crate::replay::library::clean_name(&crate::replay::default_name(&r.header)),
                    crate::replay::format::EXTENSION
                );
                r.to_bytes().ok().map(|bytes| (name, bytes))
            });
            let save = save.and_then(|(meta, body)| {
                let name = saves::SaveLibrary::export_name(&meta);
                saves::exported_bytes(&meta, &body)
                    .ok()
                    .map(|bytes| (name, bytes))
            });
            crate::feedback::Attachments { replay, save }
        });
    }

    /// Writes the report for later and sends it.
    pub(super) fn submit_feedback(&mut self, gpu: &Gpu) {
        use crate::feedback::{self as fb, System};
        if !self.feedback.form.can_submit() {
            return;
        }
        let system = System {
            version: env!("CARGO_PKG_VERSION").into(),
            os: fb::os_description(),
            gpu: gpu.name(),
            preset: self
                .settings
                .graphics
                .active_preset()
                .map_or_else(|| "Custom".into(), |p| format!("{p:?}")),
        };
        let mut report = fb::build(
            &fb::install_id(&self.paths.user),
            self.feedback.form.category,
            &self.feedback.form.description,
            &system,
            &self.feedback.form.place,
            self.feedback.form.shot(),
        );
        fb::attach(&mut report, &self.feedback.form.files());
        let id = report.report_id.clone();
        if let Err(error) = self.feedback.courier.submit(report) {
            tracing::warn!(error = %format!("{error:#}"), "feedback could not be kept for later");
        }
        self.feedback.form.sending(id);
    }

    /// Escape, Cancel or Close: back to what was under the form.
    pub(super) fn close_feedback(&mut self) {
        if self.flow.top() == Some(Overlay::Feedback) {
            self.apply(Intent::Back);
        }
    }

    /// The screenshot being taken and the reports going out.
    pub(super) fn poll_feedback(&mut self, gpu: &Gpu) {
        if let Some(result) = self.feedback.grab.poll(gpu) {
            self.feedback.form.screenshot(&mut self.host, gpu, result);
        }
        self.feedback.form.poll_files();
        let (setting, chosen) = (&self.settings.multiplayer.server, &self.feedback.server);
        let server = || match chosen {
            Some(address) => canopy_net::ServerAddress::parse(address),
            None => canopy_net::ServerAddress::resolve(setting.as_deref()),
        };
        for delivery in self.feedback.courier.poll(server) {
            self.feedback.form.delivered(&delivery);
        }
    }

    /// Whether the next frame is the feedback screenshot: the window then draws it into a
    /// texture of its own ([`crate::feedback::grab::Target`]) and calls [`Game::grab`]
    /// instead of presenting it.
    pub fn grab_due(&self) -> bool {
        self.feedback.grab.due()
    }

    /// Reads back the frame just drawn into `texture` as the feedback screenshot.
    pub fn grab(&mut self, gpu: &Gpu, texture: &wgpu::Texture) {
        self.feedback.grab.record(gpu, texture);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready() -> Screenshot {
        Screenshot::Ready {
            shot: Box::default(),
            thumb: None,
        }
    }

    #[test]
    fn submit_needs_a_description_and_the_screenshot() {
        let mut form = FeedbackForm::default();
        form.open(Place::default());
        assert!(
            !form.can_submit(),
            "nothing written, screenshot still coming"
        );
        form.description = "The ants stopped gathering".into();
        assert!(!form.can_submit(), "the screenshot is still being taken");
        form.screenshot = ready();
        assert!(form.can_submit());
        form.description = "   ".into();
        assert!(!form.can_submit());
        // Without a screenshot the report still goes.
        form.description = "x".into();
        form.screenshot = Screenshot::Missing;
        assert!(form.can_submit());
    }

    #[test]
    fn the_form_follows_its_own_report() {
        let mut form = FeedbackForm::default();
        form.open(Place::default());
        form.description = "Too strong".into();
        form.sending("ours".into());
        assert!(!form.can_submit());
        // Another report (from the outbox) finishing changes nothing.
        form.delivered(&Delivery::Sent {
            report: "older".into(),
            id: "1".into(),
        });
        assert_eq!(
            form.phase,
            Phase::Sending {
                report: "ours".into()
            }
        );
        form.delivered(&Delivery::Refused {
            report: "ours".into(),
            message: "description: too long".into(),
        });
        assert_eq!(form.phase, Phase::Editing);
        assert!(form.status.contains("too long"));
        assert_eq!(form.description, "Too strong", "kept to fix and resend");
        form.sending("again".into());
        form.delivered(&Delivery::Queued {
            report: "again".into(),
        });
        assert_eq!(form.phase, Phase::Queued);
        // The next report starts from an empty form.
        form.open(Place::default());
        assert!(form.description.is_empty());
        assert_eq!(form.phase, Phase::Editing);
    }
}
