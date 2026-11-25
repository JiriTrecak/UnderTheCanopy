//! The campaign screens (docs/campaign.md "Playing a campaign"): the campaigns to choose
//! from (`campaign.json`), one campaign's screen (`campaign-steps.json`: the steps reached
//! so far under their chapters, the next one as a larger card, Continue), the cards of its
//! stories, chapters and cinematics (`card.json`) and a mission's loading screen (the
//! `mission-view` of `loading.json`).
//!
//! Only the steps reached show: the campaign screen never names a step beyond the next.
//!
//! The campaign run ([`Run`]) lives here too: which step plays, running a story's card or
//! a mission, carrying a won mission's heroes on and moving the campaign to its next step.
//! What a campaign's progress is and how it is kept is `crate::campaign`'s.

use super::{
    Game, Input,
    dialog::{Ask, Dialog},
    flow::{Intent, Origin, Screen},
    in_match::MatchKind,
    loading::{Rerun, seed},
    ui_host::UiHost,
    widgets,
};
use crate::campaign::{Progress, Stored as _};
use crate::data::GameData;
use crate::saves::SaveBody;
use canopy_content::campaign::{CampaignPackage, Step, paragraphs};
use canopy_render::Gpu;
use canopy_ui::text::escape;
use std::collections::BTreeMap;
use std::time::Instant;

/// Seconds a chapter card stays before the campaign moves on.
pub const CHAPTER_SECONDS: f32 = 4.5;
/// Seconds a cinematic's placeholder card stays.
pub const CINEMATIC_SECONDS: f32 = 6.0;
/// Seconds before a story paragraph starts to appear, between paragraphs, and to fade in.
const REVEAL_DELAY: f32 = 0.35;
const REVEAL_STAGGER: f32 = 0.9;
const REVEAL_FADE: f32 = 1.3;
/// Seconds a story page crossfades into the next, and that the old page's text takes to go.
pub const TURN_SECONDS: f32 = 1.4;
const TEXT_OUT: f32 = 0.6;
/// Seconds a page waits after its voice ends before it turns by itself.
pub const VOICE_PAUSE: f32 = 1.0;

/// The image pack entry of asset `id`, bound for the UI.
fn image(
    host: &mut UiHost,
    gpu: &Gpu,
    data: &GameData,
    id: Option<&canopy_content::Id>,
) -> Option<canopy_ui::ImageKey> {
    let entry = widgets::asset_image(data, id?.as_str())?;
    host.pack_image(gpu, &data.pack, &entry)
}

fn set_image(host: &mut UiHost, path: &str, key: Option<canopy_ui::ImageKey>) {
    if let Some(node) = widgets::find(&host.ui, path) {
        host.ui.set_image(node, key);
    }
}

/// The race's name as the menus show it.
fn race_name(data: &GameData, race: &str) -> String {
    data.content
        .rules
        .races
        .get(race)
        .map_or_else(|| race.to_string(), |r| r.name.clone())
}

/// What a step is called on the campaign screen, and what its button says.
fn kind_label(step: &Step) -> (String, String) {
    match step {
        Step::Chapter(_) => (tr!("campaign.chapter"), tr!("campaign.begin")),
        Step::Story(_) => (tr!("campaign.story"), tr!("campaign.read")),
        Step::Mission(_) => (tr!("campaign.mission"), tr!("campaign.play")),
        Step::Cinematic(_) => (tr!("campaign.cinematic"), tr!("campaign.watch")),
        Step::EarlyAccess(_) => (tr!("campaign.early-access"), tr!("campaign.continue")),
    }
}

/// A step's title as the screens show it: the early access line's is the game's own.
pub fn step_title(step: &Step) -> String {
    match step {
        Step::EarlyAccess(_) => tr!("campaign.early-access.title"),
        _ => escape(step.title()),
    }
}

/// The art a step shows: its own, else the campaign's background.
pub fn step_art<'a>(
    campaign: &'a CampaignPackage,
    step: &'a Step,
    page: usize,
) -> Option<&'a canopy_content::Id> {
    let own = match step {
        Step::Chapter(s) => s.art.as_ref(),
        Step::Story(s) => s
            .pages
            .get(page)
            .and_then(|p| p.art.as_ref())
            .or_else(|| s.pages.iter().find_map(|p| p.art.as_ref())),
        Step::Mission(s) => s.art.as_ref(),
        Step::Cinematic(_) | Step::EarlyAccess(_) => None,
    };
    own.or(campaign.campaign.background.as_ref())
}

// --- Choosing a campaign ------------------------------------------------------------

/// Fills the campaign cards (`campaign/cards`).
pub fn show_cards(
    host: &mut UiHost,
    gpu: &Gpu,
    data: &GameData,
    progress: &BTreeMap<String, Progress>,
) {
    let Some(list) = host.ui.find("campaign/cards") else {
        return;
    };
    host.ui.set_count(list, data.campaigns.len());
    widgets::visible(&mut host.ui, "campaign/empty", data.campaigns.is_empty());
    for (i, campaign) in data.campaigns.iter().enumerate() {
        let base = format!("campaign/cards/{i}");
        let c = &campaign.campaign;
        let art = image(host, gpu, data, c.card.as_ref())
            .or_else(|| image(host, gpu, data, c.background.as_ref()));
        set_image(host, &format!("{base}/crest"), art);
        let ui = &mut host.ui;
        widgets::text(
            ui,
            &format!("{base}/chapter"),
            &tr!("campaign.the-race", race = &race_name(data, &c.race)),
        );
        widgets::text(ui, &format!("{base}/name"), &escape(campaign.name()));
        let saved = progress.get(campaign.id()).cloned().unwrap_or_default();
        let status = if saved.complete {
            tr!("campaign.complete")
        } else if saved.started() {
            c.steps.get(saved.next(c)).map_or_else(String::new, |s| {
                tr!("campaign.next", title = &step_title(s))
            })
        } else {
            tr!("campaign.not-begun")
        };
        widgets::text(ui, &format!("{base}/status"), &status);
        widgets::text(
            ui,
            &format!("{base}/play"),
            &if saved.started() {
                tr!("campaign.continue")
            } else {
                tr!("campaign.begin")
            },
        );
    }
}

/// The campaign id of card `index`.
pub fn card_id(data: &GameData, index: usize) -> Option<String> {
    data.campaigns.get(index).map(|c| c.id().to_string())
}

// --- The campaign screen --------------------------------------------------------------

/// One entry of the campaign screen's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// A chapter already begun: a heading over its steps.
    Heading { step: usize },
    /// A step reached: play it again.
    Row { step: usize },
    /// The next step, larger.
    Next { step: usize },
}

impl Entry {
    /// The step an entry's button plays (headings have none).
    pub fn step(&self) -> Option<usize> {
        match self {
            Self::Heading { .. } => None,
            Self::Row { step } | Self::Next { step } => Some(*step),
        }
    }
}

/// The steps reached so far, in order, chapters as headings and the next step as a card.
/// Nothing after the next step is listed.
pub fn entries(campaign: &CampaignPackage, progress: &Progress) -> Vec<Entry> {
    let c = &campaign.campaign;
    let next = progress.next(c);
    (0..progress.shown(c))
        .map(|step| {
            if step == next {
                Entry::Next { step }
            } else if matches!(c.steps[step], Step::Chapter(_)) {
                Entry::Heading { step }
            } else {
                Entry::Row { step }
            }
        })
        .collect()
}

/// The line under the next step's title.
fn next_line(step: &Step) -> String {
    match step {
        Step::Mission(m) => m
            .story
            .as_deref()
            .and_then(|s| paragraphs(s).into_iter().next())
            .or_else(|| m.chapter_line.clone())
            .unwrap_or_default(),
        Step::Story(s) => s
            .pages
            .first()
            .and_then(|p| paragraphs(&p.text).into_iter().next())
            .unwrap_or_default(),
        Step::Cinematic(s) => s.note.clone().unwrap_or_default(),
        Step::Chapter(_) => tr!("campaign.new-chapter"),
        Step::EarlyAccess(_) => tr!("campaign.early-access.note"),
    }
}

/// Fills the campaign screen (`campaign-steps`). Returns the list's entries, which its
/// buttons index.
pub fn show_steps(
    host: &mut UiHost,
    gpu: &Gpu,
    data: &GameData,
    campaign: &CampaignPackage,
    progress: &Progress,
) -> Vec<Entry> {
    let c = &campaign.campaign;
    let background = image(host, gpu, data, c.background.as_ref())
        .or_else(|| Some(host.ui.image_key("menu-aftermath")));
    set_image(host, "campaign-steps/art", background);
    let entries = entries(campaign, progress);
    let mut arts = Vec::new();
    for entry in &entries {
        if let Entry::Next { step } = entry {
            arts.push(image(
                host,
                gpu,
                data,
                step_art(campaign, &c.steps[*step], 0),
            ));
        }
    }
    let ui = &mut host.ui;
    widgets::text(
        ui,
        "campaign-steps/kicker",
        &tr!("campaign.race-campaign", race = &race_name(data, &c.race)),
    );
    widgets::text(ui, "campaign-steps/title", &escape(campaign.name()));
    let levels: Vec<String> = canopy_sim::Difficulty::ALL
        .iter()
        .map(|d| {
            let name = crate::text::tr(&d.text_key());
            tr!("campaign.difficulty", level = &name)
        })
        .collect();
    let level = canopy_sim::Difficulty::ALL
        .iter()
        .position(|&d| d == progress.difficulty)
        .unwrap_or(1);
    widgets::options(ui, "campaign-steps/difficulty", &levels, level);
    if let Some(list) = widgets::find(ui, "campaign-steps/steps") {
        ui.set_count(list, entries.len());
    }
    let mut arts = arts.into_iter();
    for (i, entry) in entries.iter().enumerate() {
        let base = format!("campaign-steps/steps/{i}");
        let (heading, row, next) = match entry {
            Entry::Heading { .. } => (true, false, false),
            Entry::Row { .. } => (false, true, false),
            Entry::Next { .. } => (false, false, true),
        };
        widgets::visible(ui, &format!("{base}/heading"), heading);
        widgets::visible(ui, &format!("{base}/row"), row);
        widgets::visible(ui, &format!("{base}/next"), next);
        let step = match entry {
            Entry::Heading { step } | Entry::Row { step } | Entry::Next { step } => &c.steps[*step],
        };
        let (kind, act) = kind_label(step);
        let title = step_title(step);
        // Play with AI: a mission whose map has an autoplay plan.
        let planned = step
            .mission()
            .and_then(|m| data.map(m.map_id()?))
            .is_some_and(|m| m.autoplay);
        widgets::visible(ui, &format!("{base}/row/ai"), planned);
        widgets::visible(ui, &format!("{base}/next/ai"), planned);
        match entry {
            Entry::Heading { .. } => {
                widgets::text(ui, &format!("{base}/heading/label"), &title);
            }
            Entry::Row { .. } => {
                widgets::text(ui, &format!("{base}/row/kind"), &kind);
                widgets::text(ui, &format!("{base}/row/title"), &title);
                widgets::text(ui, &format!("{base}/row/act"), &act);
            }
            Entry::Next { .. } => {
                widgets::text(
                    ui,
                    &format!("{base}/next/eyebrow"),
                    &tr!("campaign.next-kind", kind = &kind),
                );
                widgets::text(ui, &format!("{base}/next/title"), &title);
                widgets::text(ui, &format!("{base}/next/line"), &escape(&next_line(step)));
                widgets::text(ui, &format!("{base}/next/act"), &act);
                let art = arts.next().flatten();
                if let Some(node) = widgets::find(ui, &format!("{base}/next/art")) {
                    ui.set_image(node, art);
                }
                widgets::visible(ui, &format!("{base}/next/art"), art.is_some());
            }
        }
    }
    widgets::visible(ui, "campaign-steps/complete", progress.complete);
    widgets::visible(ui, "campaign-steps/reset", progress.started());
    widgets::visible(ui, "campaign-steps/continue", !progress.complete);
    widgets::text(
        ui,
        "campaign-steps/continue",
        &if progress.started() {
            tr!("campaign.continue")
        } else {
            tr!("campaign.begin")
        },
    );
    entries
}

// --- Story, chapter and cinematic cards ---------------------------------------------------

/// The card on screen: a story's page, a chapter's title or a cinematic's placeholder.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub campaign: String,
    pub step: usize,
    pub page: usize,
    /// Seconds the page (or card) has shown.
    pub time: f32,
    /// The page this one turned from: it fades out above it for [`TURN_SECONDS`].
    pub from: Option<usize>,
    /// The page's narration has been started.
    pub spoken: bool,
    /// The narration is audible, and seconds it has been silent since it ended.
    pub voiced: bool,
    pub quiet: f32,
}

impl Card {
    pub fn new(campaign: &str, step: usize) -> Self {
        Self {
            campaign: campaign.to_string(),
            step,
            page: 0,
            time: 0.0,
            from: None,
            spoken: false,
            voiced: false,
            quiet: 0.0,
        }
    }

    /// Turns to the next page, crossfading from this one.
    pub fn turn(&mut self) {
        *self = Self {
            from: Some(self.page),
            page: self.page + 1,
            ..Self::new(&self.campaign, self.step)
        };
    }

    /// The page turned from and how far it has faded (0 to 1), while it does.
    pub fn turning(&self) -> Option<(usize, f32)> {
        self.from
            .filter(|_| self.time < TURN_SECONDS)
            .map(|from| (from, self.time / TURN_SECONDS))
    }

    /// Seconds into the page at which its narration starts: as a turned page's first
    /// paragraph appears.
    pub fn voice_at(&self) -> f32 {
        if self.from.is_some() {
            TEXT_OUT + REVEAL_DELAY
        } else {
            0.0
        }
    }

    /// The clock of the page's text: a turned page's text appears once the old text is gone.
    fn text_time(&self) -> f32 {
        if self.from.is_some() {
            self.time - TEXT_OUT
        } else {
            self.time
        }
    }

    /// Seconds until every paragraph of the page has appeared.
    fn revealed_at(paragraphs: usize) -> f32 {
        REVEAL_DELAY + REVEAL_STAGGER * paragraphs.saturating_sub(1) as f32 + REVEAL_FADE
    }

    /// Continue: shows the rest of the page at once, else the next page. Returns whether
    /// the step is done.
    pub fn advance(&mut self, step: &Step) -> bool {
        match step {
            Step::Story(s) => {
                let page = s.pages.get(self.page);
                let count = page.map_or(0, |p| paragraphs(&p.text).len());
                if self.text_time() < Self::revealed_at(count) {
                    self.time += Self::revealed_at(count) - self.text_time();
                    false
                } else if self.page + 1 < s.pages.len() {
                    self.turn();
                    false
                } else {
                    true
                }
            }
            _ => true,
        }
    }

    /// Whether a timed card has shown long enough (stories wait for the player).
    pub fn due(&self, step: &Step) -> bool {
        match step {
            Step::Chapter(_) => self.time >= CHAPTER_SECONDS,
            Step::Cinematic(_) => self.time >= CINEMATIC_SECONDS,
            _ => false,
        }
    }
}

/// How far paragraph `index` has appeared after `time` seconds (0 to 1).
fn reveal(time: f32, index: usize) -> f32 {
    ((time - REVEAL_DELAY - REVEAL_STAGGER * index as f32) / REVEAL_FADE).clamp(0.0, 1.0)
}

/// Fills the card screen (`card`).
pub fn show_card(host: &mut UiHost, gpu: &Gpu, data: &GameData, card: &Card) {
    let Some(campaign) = data.campaign(&card.campaign) else {
        return;
    };
    let Some(step) = campaign.campaign.steps.get(card.step) else {
        return;
    };
    let art = image(host, gpu, data, step_art(campaign, step, card.page))
        .or_else(|| Some(host.ui.image_key("menu-aftermath")));
    set_image(host, "card/art", art);
    let turning = card.turning();
    let before =
        turning.and_then(|(from, _)| image(host, gpu, data, step_art(campaign, step, from)));
    set_image(host, "card/art-before", before);
    let ui = &mut host.ui;
    widgets::visible(ui, "card/art-before", before.is_some());
    if let (Some(node), Some((_, t))) = (widgets::find(ui, "card/art-before"), turning) {
        ui.set_opacity(node, 1.0 - t * t * (3.0 - 2.0 * t));
    }
    let story = matches!(step, Step::Story(_));
    widgets::visible(ui, "card/story", story);
    widgets::visible(ui, "card/title", !story);
    widgets::visible(ui, "card/hint", !story);
    // The art and the title come up gently.
    let fade = (card.time / 1.2).clamp(0.0, 1.0);
    if let Some(node) = widgets::find(ui, "card/art") {
        ui.set_opacity(node, if story { 1.0 } else { 0.35 + 0.65 * fade });
    }
    match step {
        Step::Story(s) => {
            // A turned page's old text fades first, then the new one appears.
            let leaving = card.from.filter(|_| card.time < TEXT_OUT);
            let page = s.pages.get(leaving.unwrap_or(card.page));
            let texts = page.map(|p| paragraphs(&p.text)).unwrap_or_default();
            widgets::text(ui, "card/story/panel/kicker", &escape(&s.title));
            if let Some(list) = widgets::find(ui, "card/story/panel/text") {
                ui.set_count(list, texts.len());
            }
            for (i, text) in texts.iter().enumerate() {
                let path = format!("card/story/panel/text/{i}");
                widgets::text(ui, &path, &escape(text));
                if let Some(node) = widgets::find(ui, &path) {
                    if leaving.is_some() {
                        ui.set_opacity(node, 1.0 - card.time / TEXT_OUT);
                        ui.set_shift(node, 0.0, 0.0);
                    } else {
                        let shown = reveal(card.text_time(), i);
                        ui.set_opacity(node, shown);
                        ui.set_shift(node, 0.0, (1.0 - shown) * 12.0);
                    }
                }
            }
            widgets::text(
                ui,
                "card/story/panel/page",
                &if s.pages.len() > 1 {
                    format!("{} / {}", card.page + 1, s.pages.len())
                } else {
                    String::new()
                },
            );
        }
        Step::Chapter(s) => {
            widgets::text(ui, "card/title/kicker", &escape(campaign.name()));
            widgets::text(ui, "card/title/name", &escape(&s.title));
            widgets::text(ui, "card/title/note", "");
        }
        Step::Cinematic(s) => {
            widgets::text(ui, "card/title/kicker", &tr!("campaign.cinematic"));
            widgets::text(ui, "card/title/name", &escape(&s.title));
            let note = match &s.note {
                Some(note) => tr!("campaign.coming-later-note", note = &escape(note)),
                None => tr!("campaign.coming-later"),
            };
            widgets::text(ui, "card/title/note", &note);
        }
        Step::EarlyAccess(_) => {
            widgets::text(ui, "card/title/kicker", &escape(campaign.name()));
            widgets::text(ui, "card/title/name", &tr!("campaign.early-access.title"));
            widgets::text(ui, "card/title/note", &tr!("campaign.early-access.note"));
        }
        Step::Mission(_) => {}
    }
    if !story {
        if let Some(node) = widgets::find(ui, "card/title") {
            ui.set_opacity(node, fade);
            ui.set_shift(node, 0.0, (1.0 - fade) * 10.0);
        }
        if let Some(node) = widgets::find(ui, "card/hint") {
            ui.set_opacity(node, ((card.time - 1.5) / 1.0).clamp(0.0, 0.8));
        }
    }
}

// --- A mission's loading screen ----------------------------------------------------------

/// What a mission's loading screen shows besides its step.
pub struct Loading<'a> {
    pub progress: f32,
    /// Loaded: the bar gives way to the prompt.
    pub ready: bool,
    pub error: Option<&'a str>,
    /// Seconds since the screen came up (the prompt's slow pulse).
    pub time: f32,
}

/// Fills `loading/mission-view` for the mission at `step` of `campaign`.
pub fn show_loading(
    host: &mut UiHost,
    gpu: &Gpu,
    data: &GameData,
    campaign: &CampaignPackage,
    step: usize,
    state: &Loading,
) {
    let Some(Step::Mission(m)) = campaign.campaign.steps.get(step) else {
        return;
    };
    let art = image(
        host,
        gpu,
        data,
        m.art.as_ref().or(campaign.campaign.background.as_ref()),
    )
    .or_else(|| Some(host.ui.image_key("menu-aftermath")));
    set_image(host, "loading/mission-view/art", art);
    let ui = &mut host.ui;
    let base = "loading/mission-view/copy";
    widgets::text(
        ui,
        &format!("{base}/chapter"),
        &escape(m.chapter_line.as_deref().unwrap_or_default()),
    );
    widgets::text(ui, &format!("{base}/title"), &escape(&m.title));
    let story = m.story.as_deref().map(paragraphs).unwrap_or_default();
    if let Some(list) = widgets::find(ui, &format!("{base}/story")) {
        ui.set_count(list, story.len());
    }
    for (i, text) in story.iter().enumerate() {
        widgets::text(ui, &format!("{base}/story/{i}"), &escape(text));
    }
    let failed = state.error.is_some();
    widgets::visible(ui, &format!("{base}/progress"), !state.ready && !failed);
    if let Some(bar) = widgets::find(ui, &format!("{base}/progress")) {
        ui.set_value(bar, state.progress);
    }
    widgets::visible(ui, &format!("{base}/prompt"), state.ready && !failed);
    if let Some(prompt) = widgets::find(ui, &format!("{base}/prompt")) {
        let pulse = 0.72 + 0.28 * (state.time * 2.2).sin();
        ui.set_opacity(prompt, pulse);
    }
    widgets::visible(ui, &format!("{base}/error"), failed);
    widgets::visible(ui, &format!("{base}/back"), failed);
    if let Some(error) = state.error {
        widgets::text(
            ui,
            &format!("{base}/error"),
            &format!("The mission could not be loaded: {}", escape(error)),
        );
    }
}

// --- The campaign run ----------------------------------------------------------------

/// Seconds a won campaign mission shows its outcome before the campaign moves on.
const VICTORY_SECONDS: f32 = 2.5;
/// Seconds a page's voice fades when the story is left.
const NARRATION_FADE: f32 = 0.8;

/// The campaign being played: each campaign's progress as last read, the step playing,
/// the card on screen and the campaign screen's list.
#[derive(Default)]
pub struct Run {
    /// The player's progress through each campaign, by campaign id.
    pub progress: BTreeMap<String, Progress>,
    /// The campaign step being played (a card or a mission), if any.
    pub play: Option<crate::campaign::Playing>,
    /// Steps run from now on play with their missions' autoplay plans (Play with AI);
    /// until the campaign screen shows again.
    pub autoplay: bool,
    /// The story, chapter or cinematic card on screen.
    pub card: Option<Card>,
    /// The campaign screen's list, which its buttons index.
    pub entries: Vec<Entry>,
    /// Frames the campaign screen keeps its list scrolled to the newest step.
    pub scroll_steps: u32,
    /// A won campaign mission moves on at this moment.
    pub advance_at: Option<Instant>,
}

impl Run {
    /// The campaign's progress as last read.
    pub fn progress_of(&self, campaign: &str) -> Progress {
        self.progress.get(campaign).cloned().unwrap_or_default()
    }
}

/// The campaign screens' actions (`campaign.*`, `steps.*`, `card.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// A campaign's card: its screen.
    Play,
    Back,
    /// The next step, straight through.
    Continue,
    Difficulty,
    Reset,
    /// A reached step, played again (or the next one).
    Step,
    /// A step played by its mission's autoplay plan.
    Autoplay,
    /// A card: the rest of the page, the next page or the next step.
    Next,
    Skip,
}

impl Act {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "campaign.play" => Self::Play,
            "campaign.back" | "steps.back" => Self::Back,
            "steps.continue" => Self::Continue,
            "steps.difficulty" => Self::Difficulty,
            "steps.reset" => Self::Reset,
            "steps.act" => Self::Step,
            "steps.autoplay" => Self::Autoplay,
            "card.next" => Self::Next,
            "card.skip" => Self::Skip,
            _ => return None,
        })
    }
}

impl Game {
    pub(super) fn campaign_act(&mut self, act: Act, input: &Input<'_>, data: &GameData) {
        if !input.clicked && act != Act::Difficulty {
            return;
        }
        let open = match self.flow.screen() {
            Screen::Campaign { campaign } => Some(campaign.clone()),
            _ => None,
        };
        match act {
            Act::Play => {
                if let Some(id) = input.index.and_then(|i| card_id(data, i)) {
                    self.navigate(Intent::Open(Screen::Campaign { campaign: id }));
                }
            }
            Act::Back => self.navigate(Intent::Back),
            Act::Continue => {
                if let Some(campaign) = open {
                    self.continue_campaign(&campaign);
                }
            }
            Act::Difficulty => {
                if let (Some(campaign), Some(&difficulty)) = (
                    open,
                    input
                        .selected
                        .and_then(|o| canopy_sim::Difficulty::ALL.get(o)),
                ) {
                    let mut progress = self.campaign.progress_of(&campaign);
                    if progress.difficulty != difficulty {
                        progress.difficulty = difficulty;
                        self.store_progress(&campaign, progress);
                    }
                }
            }
            Act::Reset => {
                if let Some(campaign) = open {
                    self.ask_reset(&campaign);
                }
            }
            Act::Step | Act::Autoplay => {
                if let (Some(campaign), Some(step)) = (
                    open,
                    input
                        .index
                        .and_then(|i| self.campaign.entries.get(i))
                        .and_then(Entry::step),
                ) && let Some(c) = data.campaign(&campaign)
                {
                    let next = self.campaign.progress_of(&campaign).next(&c.campaign);
                    if act == Act::Autoplay {
                        self.campaign.autoplay = true;
                    }
                    self.run_step(&campaign, step, step == next);
                }
            }
            Act::Next => self.card_next(),
            Act::Skip => self.finish_step(),
        }
    }

    /// A campaign screen came up: the campaigns' progress is read again; a campaign's
    /// screen ends any step and its voice and music; a step's card starts with its music.
    pub(super) fn enter_campaign(&mut self, data: &GameData, screen: &Screen) {
        match screen {
            Screen::Campaigns => {
                for c in &data.campaigns {
                    self.campaign
                        .progress
                        .insert(c.id().to_string(), Progress::load(&self.paths, c.id()));
                }
            }
            Screen::Campaign { campaign } => {
                let progress = Progress::load(&self.paths, campaign);
                self.campaign.progress.insert(campaign.clone(), progress);
                self.campaign.play = None;
                self.campaign.autoplay = false;
                self.campaign.card = None;
                self.audio
                    .hush(canopy_audio::Category::Dialogue, NARRATION_FADE);
                self.campaign.scroll_steps = 20;
                self.audio.stop_music(1.5);
            }
            Screen::Step { campaign, step } => {
                self.campaign.card = Some(Card::new(campaign, *step));
                if let Some(c) = data.campaign(campaign)
                    && let Some(s) = c.campaign.steps.get(*step)
                {
                    self.play_step_music(data, s);
                }
            }
            _ => {}
        }
    }

    /// The campaigns' cards, a campaign's screen or a step's card.
    pub(super) fn show_campaign(&mut self, gpu: &Gpu, screen: &Screen) {
        let Some(data) = self.data.clone() else {
            return;
        };
        match screen {
            Screen::Campaigns => show_cards(&mut self.host, gpu, &data, &self.campaign.progress),
            Screen::Campaign { campaign } => {
                let Some(c) = data.campaign(campaign) else {
                    return;
                };
                let progress = self.campaign.progress_of(campaign);
                self.campaign.entries = show_steps(&mut self.host, gpu, &data, c, &progress);
                // The newest step is at the bottom: keep it in view as the list settles.
                if self.campaign.scroll_steps > 0 {
                    self.campaign.scroll_steps -= 1;
                    if let Some(list) = self.host.ui.find("campaign-steps/steps") {
                        self.host.ui.scroll_to_end(list);
                    }
                }
            }
            Screen::Step { .. } => {
                if let Some(card) = &self.campaign.card {
                    show_card(&mut self.host, gpu, &data, card);
                }
            }
            _ => {}
        }
    }

    /// Continue on the campaign screen: the next step, straight through.
    pub(super) fn continue_campaign(&mut self, campaign: &str) {
        let Some(data) = self.data.clone() else {
            return;
        };
        let Some(c) = data.campaign(campaign) else {
            return;
        };
        let next = self.campaign.progress_of(campaign).next(&c.campaign);
        if next < c.campaign.steps.len() {
            self.run_step(campaign, next, true);
        }
    }

    /// Plays step `step`: a mission loads, a story, chapter or cinematic shows its card.
    /// `straight`: it is the next step, and finishing it moves the campaign on.
    pub(super) fn run_step(&mut self, campaign: &str, step: usize, straight: bool) {
        let Some(data) = self.data.clone() else {
            return;
        };
        let Some(c) = data.campaign(campaign).cloned() else {
            return;
        };
        let Some(kind) = c.campaign.steps.get(step) else {
            return;
        };
        self.campaign.play = Some(crate::campaign::Playing {
            campaign: campaign.to_string(),
            step,
            straight,
            autoplay: self.campaign.autoplay,
        });
        let screen = Screen::Step {
            campaign: campaign.to_string(),
            step,
        };
        match kind {
            Step::Mission(_) => self.begin_mission(&data, &c, step),
            _ if matches!(self.flow.screen(), Screen::Campaign { .. }) => {
                self.navigate(Intent::Open(screen));
            }
            _ => {
                self.navigate(Intent::Proceed(screen));
            }
        }
    }

    /// The step being played is done: progress moves on (straight through), then the next
    /// step runs, or the campaign screen comes back.
    pub(super) fn finish_step(&mut self) {
        self.audio
            .hush(canopy_audio::Category::Dialogue, NARRATION_FADE);
        let Some(data) = self.data.clone() else {
            return;
        };
        let Some(play) = self.campaign.play.clone() else {
            // A card without a play (should not happen): back to the campaign.
            self.navigate(Intent::Back);
            return;
        };
        let Some(c) = data.campaign(&play.campaign).cloned() else {
            return;
        };
        if play.straight {
            let mut progress = self.campaign.progress_of(&play.campaign);
            progress.finish(&c.campaign, play.step);
            self.store_progress(&play.campaign, progress);
        }
        self.after_step(&c, &play);
    }

    /// Where the campaign goes after `play`'s step.
    pub(super) fn after_step(&mut self, c: &CampaignPackage, play: &crate::campaign::Playing) {
        match crate::campaign::after(&c.campaign, play.step, play.straight) {
            crate::campaign::After::Step(next) => self.run_step(&play.campaign, next, true),
            crate::campaign::After::Screen => {
                self.campaign.play = None;
                self.audio.stop_music(1.5);
                self.navigate(Intent::Proceed(Screen::Campaign {
                    campaign: play.campaign.clone(),
                }));
            }
        }
    }

    pub(super) fn store_progress(&mut self, campaign: &str, progress: Progress) {
        if let Err(error) = progress.save(&self.paths, campaign) {
            tracing::warn!(%error, "cannot save campaign progress");
        }
        self.campaign
            .progress
            .insert(campaign.to_string(), progress);
    }

    /// Continue on a card: the rest of the page, the next page, or the next step.
    pub(super) fn card_next(&mut self) {
        let Some(data) = self.data.clone() else {
            return;
        };
        let Some(card) = &mut self.campaign.card else {
            return;
        };
        let Some(step) = data
            .campaign(&card.campaign)
            .and_then(|c| c.campaign.steps.get(card.step))
        else {
            return;
        };
        let page = card.page;
        if card.advance(step) {
            self.finish_step();
        } else if card.page != page {
            // Turned by hand: the old page's voice gives way.
            self.audio.hush(canopy_audio::Category::Dialogue, 0.5);
        }
    }

    /// Loads the mission at `step` of campaign `c`: player 1 plays the campaign's race,
    /// computer players of the campaign's difficulty take the other starts, and the
    /// campaign hands it its tech, carried heroes, level cap, variables and difficulty.
    pub(super) fn begin_mission(&mut self, data: &GameData, c: &CampaignPackage, step: usize) {
        let Some(mission) = c.campaign.steps.get(step).and_then(|s| s.mission()) else {
            return;
        };
        let Some(map) = mission.map_id().and_then(|m| data.map(m)) else {
            return;
        };
        let start = self
            .campaign
            .progress_of(c.id())
            .start(&c.campaign, &data.content, step);
        let mut slots = vec![canopy_sim::Slot {
            difficulty: Default::default(),
            player: 0,
            kind: canopy_sim::SlotKind::Human,
            name: Some(self.settings.display_name()),
            team: None,
            hero: None,
            race: Some(c.campaign.race.clone()),
        }];
        // Players with a start are computer players (`mission.players` refines this).
        for &player in map.starts.iter().filter(|&&p| p > 1) {
            slots.push(canopy_sim::Slot {
                difficulty: start.difficulty,
                player: player - 1,
                kind: canopy_sim::SlotKind::Ai,
                name: None,
                team: None,
                hero: None,
                race: None,
            });
        }
        let setup = canopy_sim::MatchSetup {
            seed: seed(),
            slots,
            ..Default::default()
        };
        self.play_step_music(data, &c.campaign.steps[step]);
        self.start_rerun(Rerun {
            map: mission.map_id().unwrap_or_default().to_string(),
            setup,
            me: Some(0),
            kind: MatchKind::Campaign,
            origin: Origin::Campaign {
                campaign: c.id().to_string(),
            },
            colors: None,
            campaign: Some(start),
            autoplay: self.campaign.play.as_ref().is_some_and(|p| p.autoplay),
        });
    }

    /// The campaign step a save on `map` belongs to (the furthest step reached that plays
    /// it), and what it starts with.
    pub(super) fn campaign_of_save(
        &mut self,
        data: &GameData,
        map: &str,
    ) -> Option<(
        crate::campaign::Playing,
        canopy_sim::campaign::CampaignStart,
    )> {
        let c = data.campaign(data.map(map)?.campaign.as_deref()?)?.clone();
        let progress = Progress::load(&self.paths, c.id());
        let next = progress.next(&c.campaign);
        let step = (0..c.campaign.steps.len())
            .rev()
            .filter(|&i| i <= next)
            .find(|&i| {
                c.campaign.steps[i]
                    .mission()
                    .is_some_and(|m| m.map_id() == Some(map))
            })?;
        let start = progress.start(&c.campaign, &data.content, step);
        self.campaign.progress.insert(c.id().to_string(), progress);
        Some((
            crate::campaign::Playing {
                campaign: c.id().to_string(),
                step,
                straight: step == next,
                autoplay: false,
            },
            start,
        ))
    }

    /// The campaign step that plays `map`, when a campaign holds it.
    pub(super) fn mission_step(&self, map: &str) -> Option<(String, usize)> {
        let data = self.data.as_ref()?;
        let campaign = data.campaign(data.map(map)?.campaign.as_deref()?)?;
        let step = campaign
            .campaign
            .steps
            .iter()
            .position(|s| s.mission().is_some_and(|m| m.map_id() == Some(map)))?;
        Some((campaign.id().to_string(), step))
    }

    /// A card's clock (timed cards move on by themselves) and a won mission's pause
    /// before the campaign moves on.
    pub(super) fn update_campaign(&mut self, dt: f32) {
        if let Some(card) = &mut self.campaign.card
            && matches!(self.flow.screen(), Screen::Step { .. })
            && self.flow.overlays().is_empty()
            && !self.fading_out
        {
            card.time += dt;
            let speak = !card.spoken && card.time >= card.voice_at();
            if speak {
                card.spoken = true;
            }
            // A page read aloud turns by itself a moment after its voice ends.
            if card.voiced && !self.audio.speaking(canopy_audio::Category::Dialogue) {
                card.quiet += dt;
            }
            let page = card.page;
            let quiet = card.voiced && card.quiet >= VOICE_PAUSE;
            let next = self.data.clone().and_then(|data| {
                let c = data.campaign(&card.campaign)?;
                let step = c.campaign.steps.get(card.step)?;
                let (narration, more) = match step {
                    Step::Story(s) => (
                        s.pages.get(page)?.narration.clone().filter(|_| speak),
                        page + 1 < s.pages.len(),
                    ),
                    _ => (None, false),
                };
                Some((card.due(step), narration, quiet && more, data.clone()))
            });
            if let Some((due, narration, turn, data)) = next {
                if turn && let Some(card) = &mut self.campaign.card {
                    card.turn();
                }
                if let Some(asset) = narration {
                    let voiced = self.play_narration(&data, asset.as_str());
                    if let Some(card) = &mut self.campaign.card {
                        card.voiced = voiced;
                    }
                }
                if due {
                    self.finish_step();
                }
            }
        }
        if self
            .campaign
            .advance_at
            .is_some_and(|at| Instant::now() >= at && !self.fading_out)
        {
            self.campaign.advance_at = None;
            self.after_victory();
        }
    }

    /// A won campaign mission's pause is over: the campaign moves on.
    pub(super) fn after_victory(&mut self) {
        let Some(data) = self.data.clone() else {
            return;
        };
        let Some(play) = self.campaign.play.clone() else {
            self.apply(Intent::LeaveMatch);
            return;
        };
        let Some(c) = data.campaign(&play.campaign).cloned() else {
            return;
        };
        self.after_step(&c, &play);
    }

    /// Reset campaign on the campaign screen: asks first, then clears its progress.
    pub(super) fn ask_reset(&mut self, campaign: &str) {
        let Some(name) = self
            .data
            .as_ref()
            .and_then(|d| d.campaign(campaign))
            .map(|c| escape(c.name()))
        else {
            return;
        };
        self.ask(Dialog {
            ask: Ask::ResetCampaign(campaign.to_string()),
            title: tr!("campaign.reset-q"),
            body: tr!("campaign.reset-body", name = &name),
            confirm: tr!("campaign.reset"),
        });
    }

    /// Clears a campaign's progress (asked first); the story starts over at the level the
    /// player chose.
    pub(super) fn reset_campaign(&mut self, campaign: &str) {
        let difficulty = self.campaign.progress_of(campaign).difficulty;
        self.store_progress(
            campaign,
            Progress {
                difficulty,
                ..Default::default()
            },
        );
    }

    /// A campaign mission was won. Played straight through, its heroes and campaign
    /// variables carry on (docs/campaign.md) and the victory shows a moment before the
    /// next step: true then, and the result does not show.
    pub(super) fn won_mission(&mut self, data: &GameData, save: Option<&SaveBody>) -> bool {
        let Some(play) = self.campaign.play.clone().filter(|p| p.straight) else {
            return false;
        };
        let map_id = self.playing.as_ref().map(|p| p.map_id.clone());
        if let (Some(c), Some(body), Some(map_id)) = (data.campaign(&play.campaign), save, map_id) {
            let content = data
                .content_for(&self.paths, &map_id)
                .unwrap_or_else(|_| data.content.clone());
            let catalog = canopy_sim::catalog::Catalog::new(content);
            let state = &body.world.state;
            let heroes = canopy_sim::campaign::carried(state, &catalog, 0);
            let variables = state
                .campaign
                .as_ref()
                .map(|c| c.variables.clone())
                .unwrap_or_default();
            let mut progress = self.campaign.progress_of(&play.campaign);
            progress.won(&c.campaign, play.step, heroes, &variables);
            self.store_progress(&play.campaign, progress);
        }
        self.campaign.advance_at =
            Some(Instant::now() + std::time::Duration::from_secs_f32(VICTORY_SECONDS));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn package() -> CampaignPackage {
        let root = crate::settings::temp_folder("campaign-screen").join("c.utcc");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("package.json"),
            json!({"format": 1, "id": "c", "kind": "campaign", "name": "C", "version": "1.0.0"})
                .to_string(),
        )
        .unwrap();
        CampaignPackage {
            package: canopy_content::package::Package::open(&root).unwrap(),
            campaign: serde_json::from_value(json!({
                "race": "red",
                "steps": [
                    {"kind": "chapter", "id": "one", "title": "One"},
                    {"kind": "story", "id": "tale", "title": "Tale",
                     "pages": [{"text": "a\n\nb"}, {"text": "c"}]},
                    {"kind": "mission", "id": "first", "map": "a", "title": "First"},
                    {"kind": "chapter", "id": "two", "title": "Two"},
                    {"kind": "mission", "id": "second", "map": "b", "title": "Second"}
                ]
            }))
            .unwrap(),
            missions: Vec::new(),
            origin: canopy_content::campaign::Origin::Shipped,
        }
    }

    #[test]
    fn the_screen_lists_only_what_was_reached() {
        let campaign = package();
        let c = &campaign.campaign;
        let mut progress = Progress::default();
        assert_eq!(entries(&campaign, &progress), vec![Entry::Next { step: 0 }]);
        progress.finish(c, 0);
        progress.finish(c, 1);
        assert_eq!(
            entries(&campaign, &progress),
            vec![
                Entry::Heading { step: 0 },
                Entry::Row { step: 1 },
                Entry::Next { step: 2 }
            ]
        );
        for step in 2..5 {
            progress.finish(c, step);
        }
        let all = entries(&campaign, &progress);
        assert_eq!(all.len(), 5);
        assert!(!all.iter().any(|e| matches!(e, Entry::Next { .. })));
        assert_eq!(all[3], Entry::Heading { step: 3 });
        assert_eq!(all[4].step(), Some(4));
    }

    #[test]
    fn a_story_reveals_its_page_then_turns_it() {
        let campaign = package();
        let story = &campaign.campaign.steps[1];
        let mut card = Card::new("c", 1);
        assert_eq!(reveal(0.0, 0), 0.0);
        // The first Continue shows the whole page; the next turns it.
        assert!(!card.advance(story));
        assert_eq!(reveal(card.time, 1), 1.0);
        assert!(!card.advance(story));
        assert_eq!((card.page, card.time, card.from), (1, 0.0, Some(0)));
        // The turned page fades out above it, and its text comes after the old one's.
        assert_eq!(card.turning(), Some((0, 0.0)));
        assert!(!card.advance(story));
        assert_eq!(
            card.turning(),
            None,
            "a Continue during the turn shows the page"
        );
        assert_eq!(reveal(card.text_time(), 0), 1.0);
        card.time = 10.0;
        assert!(card.advance(story), "the last page ends the story");
        let chapter = &campaign.campaign.steps[0];
        let mut title = Card::new("c", 0);
        assert!(!title.due(chapter));
        title.time = CHAPTER_SECONDS;
        assert!(title.due(chapter));
        assert!(title.advance(chapter));
    }
}
