//! `Debug`: lines for the map's maker ([`crate::mission::log`]). Nothing here reads or
//! changes the match.

use super::{Api, Args, Reply};
use crate::mission::{
    log::{self, Note},
    sandbox::Scalar,
};

pub fn log(api: &mut Api, a: &Args) -> Reply {
    let lines = api
        .notes
        .iter()
        .filter(|n| matches!(n, Note::Line(_)))
        .count();
    if lines < log::LINES_PER_RUN {
        let text = match a.get(0).raw() {
            Scalar::String(text) => text.clone(),
            other => shown(other),
        };
        api.notes.push(Note::Line(log::clipped(text)));
    } else if lines == log::LINES_PER_RUN {
        api.notes.push(Note::Line(format!(
            "… more than {} lines this run: the rest are dropped",
            log::LINES_PER_RUN
        )));
    }
    Ok(Vec::new())
}

/// A value as Lua would write it as a literal: tables with their entries (names sorted, as
/// every table crossing to the API), handles as they print.
fn shown(value: &Scalar) -> String {
    match value {
        Scalar::Nil => "nil".into(),
        Scalar::Boolean(b) => b.to_string(),
        Scalar::Integer(i) => i.to_string(),
        Scalar::Number(n) => n.to_string(),
        Scalar::String(s) => format!("{s:?}"),
        Scalar::Handle(h) => format!("{}({})", h.kind.name(), h.key),
        Scalar::List(items) => {
            let items: Vec<String> = items.iter().map(shown).collect();
            format!("{{{}}}", items.join(", "))
        }
        Scalar::Table(entries) => {
            let entries: Vec<String> = entries
                .iter()
                .map(|(k, v)| format!("{k} = {}", shown(v)))
                .collect();
            format!("{{{}}}", entries.join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mission::sandbox::{Handle, Kind};

    #[test]
    fn values_are_shown_as_literals() {
        let value = Scalar::table(vec![
            ("wave".into(), Scalar::Integer(3)),
            (
                "grubs".into(),
                Scalar::List(vec![
                    Scalar::Handle(Handle::new(Kind::Unit, "created.4")),
                    Scalar::String("x".into()),
                ]),
            ),
            ("rate".into(), Scalar::Number(0.5)),
        ]);
        assert_eq!(
            shown(&value),
            "{grubs = {Unit(created.4), \"x\"}, rate = 0.5, wave = 3}"
        );
    }
}
