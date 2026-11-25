//! What a map script writes for its maker, outside the match (docs/scripting.md
//! "Debugging"): `Debug.Log` lines and the API's warnings (a text key the library lacks, a
//! layout or interface node the map does not have).
//!
//! None of it is state: saves, replays and digests never see it, so logging changes
//! nothing a match plays. The game's log prints each line as it comes (tracing, target
//! `canopy::script`); tools take them ([`Log::take`]). A run that fails keeps the lines it
//! wrote before the failure: they are what explains it.

use std::collections::{BTreeSet, VecDeque};

/// Lines a run may write; the rest of that run's are dropped.
pub const LINES_PER_RUN: usize = 100;
/// Characters a line keeps.
pub const LINE_CHARACTERS: usize = 1000;
/// Lines kept for tools that have not taken them; the oldest go first.
const KEPT: usize = 1000;

/// What a run wrote, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// A `Debug.Log` line.
    Line(String),
    /// A warning about what the script names, once per `subject` a match (a key, a path).
    Warning { subject: String, text: String },
}

/// A line as tools print it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub tick: u32,
    pub warning: bool,
    pub text: String,
}

/// A match's script log: lines not yet taken and the subjects already warned about.
#[derive(Debug, Default)]
pub struct Log {
    lines: VecDeque<Line>,
    warned: BTreeSet<String>,
}

impl Log {
    /// Writes a run's notes at `tick`: lines to the game's log and for tools, each
    /// warning only the first time its subject comes up.
    pub fn write(&mut self, tick: u32, notes: Vec<Note>) {
        for note in notes {
            let (warning, text) = match note {
                Note::Line(text) => (false, text),
                Note::Warning { subject, text } => {
                    if !self.warned.insert(subject) {
                        continue;
                    }
                    (true, text)
                }
            };
            if warning {
                tracing::warn!(target: "canopy::script", tick, "{text}");
            } else {
                tracing::info!(target: "canopy::script", tick, "{text}");
            }
            if self.lines.len() == KEPT {
                self.lines.pop_front();
            }
            self.lines.push_back(Line {
                tick,
                warning,
                text,
            });
        }
    }

    /// The lines written since the last take.
    pub fn take(&mut self) -> Vec<Line> {
        self.lines.drain(..).collect()
    }
}

/// A line cut to [`LINE_CHARACTERS`].
pub fn clipped(text: String) -> String {
    match text.char_indices().nth(LINE_CHARACTERS) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warnings_come_once_per_subject_and_lines_every_time() {
        let mut log = Log::default();
        let warn = |subject: &str| Note::Warning {
            subject: subject.into(),
            text: format!("no text for {subject}"),
        };
        log.write(
            4,
            vec![Note::Line("a".into()), warn("line.x"), warn("line.x")],
        );
        log.write(
            8,
            vec![Note::Line("a".into()), warn("line.x"), warn("line.y")],
        );
        let texts: Vec<(u32, bool, String)> = log
            .take()
            .into_iter()
            .map(|l| (l.tick, l.warning, l.text))
            .collect();
        assert_eq!(
            texts,
            [
                (4, false, "a".to_string()),
                (4, true, "no text for line.x".to_string()),
                (8, false, "a".to_string()),
                (8, true, "no text for line.y".to_string()),
            ]
        );
        assert!(log.take().is_empty());
    }
}
