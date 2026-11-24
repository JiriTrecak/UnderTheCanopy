//! `Objective` (the map's objectives and the objective line) and `Talk` (lines with
//! portraits and lines units speak).

use super::{Api, Arg, Args, Reply, alive, none, one, round};
use crate::mission::{
    TICKS_PER_SECOND, push_event,
    sandbox::Scalar,
    state::{Dialogue, MapEvent, ObjectiveState},
};
use canopy_content::map::Objective;

/// The longest a line's voice counts, seconds.
const LONGEST_VOICE: f64 = 600.0;
/// Reading time of a line without a length: a second plus this many characters a second,
/// within [`LINE_SECONDS`].
const READING_RATE: f64 = 15.0;
const LINE_SECONDS: (f64, f64) = (2.5, 20.0);
/// Seconds a voiced line stays after its voice ends.
const VOICE_TAIL: f64 = 0.4;

impl<'a> Api<'a> {
    fn objective(&self, a: &Args) -> Result<&'a Objective, String> {
        let id = a.get(0).text()?;
        self.script
            .objective(id)
            .ok_or_else(|| format!("Unknown objective: {id}"))
    }

    /// Whether a line still shows: a cinematic one until its paused time runs out.
    pub(super) fn dialogue_busy(&self) -> bool {
        self.draft.dialogue.as_ref().is_some_and(|d| {
            if d.cinematic {
                d.remaining > 0
            } else {
                d.until > self.state.tick
            }
        })
    }

    /// A line showing for `seconds`, else as long as it reads, and never shorter than its
    /// voice.
    fn line_ticks(&self, line: &str, seconds: Option<f64>) -> u32 {
        let ticks = match seconds {
            None => reading_ticks(self.catalog, line),
            Some(s) => round(s * f64::from(TICKS_PER_SECOND)) as u32,
        };
        ticks.max(voice_ticks(self.catalog, line))
    }

    fn show(&mut self, mut line: Dialogue) {
        line.id = self.draft.next_dialogue;
        self.draft.next_dialogue += 1;
        self.draft.dialogue = Some(line);
    }
}

/// How long a line shows when the script gives no time: as long as it reads. A line named
/// by key reads as long as its source text (D96), so every player computes the same
/// duration, whatever language they read it in.
fn reading_ticks(catalog: &crate::catalog::Catalog, line: &str) -> u32 {
    let source = catalog.content.text.get(line).unwrap_or(line);
    let reading = 1.0 + source.chars().count() as f64 / READING_RATE;
    round(reading.clamp(LINE_SECONDS.0, LINE_SECONDS.1) * f64::from(TICKS_PER_SECOND)) as u32
}

/// How long a voiced line's voice speaks, with a short tail (0 without a voice): no line
/// ends before its voice does.
fn voice_ticks(catalog: &crate::catalog::Catalog, line: &str) -> u32 {
    catalog.content.voice_seconds(line).map_or(0, |seconds| {
        round((seconds.min(LONGEST_VOICE) + VOICE_TAIL) * f64::from(TICKS_PER_SECOND)) as u32
    })
}

/// A primary objective starts only once no other primary one is active; it sets the line.
pub fn objective_begin(api: &mut Api, a: &Args) -> Reply {
    let objective = api.objective(a)?;
    if api.draft.objective_states.contains_key(&objective.id) {
        return Err(format!("Objective already started: {}", objective.id));
    }
    if !objective.optional
        && api.script.objectives().iter().any(|other| {
            !other.optional
                && api.draft.objective_states.get(&other.id) == Some(&ObjectiveState::Active)
        })
    {
        return Err("Complete the current primary objective before starting another".into());
    }
    api.draft
        .objective_states
        .insert(objective.id.clone(), ObjectiveState::Active);
    push_event(
        &mut api.draft,
        MapEvent::Objective {
            id: objective.id.clone(),
            state: ObjectiveState::Active,
        },
    );
    if !objective.optional {
        api.draft.objective = objective.description.clone();
    }
    none()
}

pub fn objective_complete(api: &mut Api, a: &Args) -> Reply {
    end(api, a, ObjectiveState::Completed)
}

pub fn objective_fail(api: &mut Api, a: &Args) -> Reply {
    end(api, a, ObjectiveState::Failed)
}

fn end(api: &mut Api, a: &Args, end: ObjectiveState) -> Reply {
    let objective = api.objective(a)?;
    match api.draft.objective_states.get_mut(&objective.id) {
        Some(state) if *state == ObjectiveState::Active => {
            *state = end;
            push_event(
                &mut api.draft,
                MapEvent::Objective {
                    id: objective.id.clone(),
                    state: end,
                },
            );
            none()
        }
        _ => Err(format!("Objective is not active: {}", objective.id)),
    }
}

pub fn objective_get_state(api: &mut Api, a: &Args) -> Reply {
    let id = a.get(0).text()?;
    one(match api.draft.objective_states.get(id) {
        Some(state) => Scalar::String(objective_name(*state).into()),
        None => Scalar::Nil,
    })
}

/// An objective state as `Enum.Objective` names it.
pub(super) fn objective_name(state: ObjectiveState) -> &'static str {
    match state {
        ObjectiveState::Active => "Active",
        ObjectiveState::Completed => "Completed",
        ObjectiveState::Failed => "Failed",
    }
}

pub fn objective_set_text(api: &mut Api, a: &Args) -> Reply {
    api.draft.objective = a.get(0).text()?.to_string();
    none()
}

/// A line with a portrait, spoken by an actor of the portrait's definition when one is
/// named; a cinematic line holds the game while it shows ([`crate::mission::pause`]).
pub fn talk_say(api: &mut Api, a: &Args) -> Reply {
    let options = a.get(3);
    let cinematic = options
        .field("cinematic")
        .opt()
        .map(Arg::flag)
        .transpose()?
        .unwrap_or(false);
    let id = a.get(1).text()?;
    let portrait = api
        .definition(id)
        .ok_or_else(|| format!("No definition {id} for the portrait"))?;
    let actor = match options.field("actor").opt() {
        None => None,
        Some(actor) => match api.entity(actor.unit()?)? {
            Some(e)
                if e.unit.is_some() && alive(e) && api.catalog.id(e.definition) == &portrait.id =>
            {
                Some(e.id)
            }
            _ => {
                return Err("The actor must be a living unit of the portrait's definition".into());
            }
        },
    };
    let speaker = a.get(0).text()?.to_string();
    let line = a.get(2).text()?.to_string();
    let seconds = options
        .field("seconds")
        .opt()
        .map(Arg::number)
        .transpose()?;
    let ticks = api.line_ticks(&line, seconds);
    api.show(Dialogue {
        id: 0,
        actor,
        speaker,
        portrait: portrait.id.clone(),
        text: line,
        duration_ticks: ticks,
        cinematic,
        remaining: if cinematic { ticks } else { 0 },
        until: api.state.tick + ticks,
    });
    none()
}

/// A living unit says a line under its own name, or the speaker's key given.
pub fn talk_speak(api: &mut Api, a: &Args) -> Reply {
    let speaker = api
        .entity(a.get(0).unit()?)?
        .filter(|e| e.unit.is_some() && alive(e))
        .ok_or("The speaker must be a living unit")?;
    let definition = api.catalog.get(speaker.definition);
    let line = a.get(1).text()?.to_string();
    let options = a.get(2);
    let seconds = options
        .field("seconds")
        .opt()
        .map(Arg::number)
        .transpose()?;
    let ticks = api.line_ticks(&line, seconds);
    let name = match options.field("speaker").opt() {
        // The speaker's own name, as a text library key.
        None => format!("{}.name", definition.id),
        Some(name) => name.text()?.to_string(),
    };
    api.show(Dialogue {
        id: 0,
        actor: Some(speaker.id),
        speaker: name,
        portrait: definition.id.clone(),
        text: line,
        duration_ticks: ticks,
        cinematic: false,
        remaining: 0,
        until: api.state.tick + ticks,
    });
    none()
}

pub fn talk_is_busy(api: &mut Api, _: &Args) -> Reply {
    one(Scalar::Boolean(api.dialogue_busy()))
}
