//! The editor's operations on whole elements: renaming an id and deleting an element. Each
//! builds the one undo step (an [`Edit`]) from the element's uses and is refused with the
//! reason the user would read; the rail's dialogs and the tools (`rename_id`,
//! `delete_element`) both call them, so an agent's result is the user's. Campaign steps
//! have theirs in `campaign::ops`. Nothing here draws.

use crate::document::{Command, Context};
use crate::library::Kind;
use crate::references::{self, Use};
use crate::tabs::Edit;
use serde_json::Value;

/// Why `new` cannot replace the id `old`, if it cannot: unchanged, not an id, or another
/// element's (`ids`, sorted).
pub fn rename_problem(old: &str, new: &str, ids: &[String]) -> Option<String> {
    if new == old {
        Some("Type the new id.".into())
    } else if let Err(error) = canopy_content::Id::new(new) {
        Some(error)
    } else if ids.binary_search(&new.to_string()).is_ok() {
        Some("Another element has this id.".into())
    } else {
        None
    }
}

/// The step that renames the element of `document` from `old` to `new` and every use of
/// it (`uses`, text-library keys included, D96); `value` reads a document as it is now.
pub fn rename(
    document: &str,
    old: &str,
    new: &str,
    ids: &[String],
    uses: &[Use],
    editor: Kind,
    value: impl FnMut(&str) -> Option<Value>,
) -> Result<Edit, String> {
    if let Some(problem) = rename_problem(old, new, ids) {
        return Err(problem);
    }
    Ok(Edit {
        label: format!("Rename {old} to {new}"),
        context: Context {
            editor,
            document: document.to_string(),
            pointer: Some("/id".into()),
        },
        commands: references::rename(uses, new, value),
        merge: None,
    })
}

/// The element's own entries in the text library (its name and description, D96): not
/// uses, they go with it.
fn own_text<'a>(document: &str, uses: &'a [Use]) -> impl Iterator<Item = &'a Use> {
    uses.iter()
        .filter(move |u| u.key && u.around.is_some() && u.document != document)
}

/// The uses that keep the element of `document` from being deleted: every use outside
/// its own document but its own text.
pub fn uses_elsewhere<'a>(document: &str, uses: &'a [Use]) -> Vec<&'a Use> {
    uses.iter()
        .filter(|u| u.document != document && !(u.key && u.around.is_some()))
        .collect()
}

/// The step that deletes the element `id` of `document` with its own text, refused while
/// anything else uses it.
pub fn delete(document: &str, id: &str, uses: &[Use], editor: Kind) -> Result<Edit, String> {
    let elsewhere = uses_elsewhere(document, uses);
    if let Some(first) = elsewhere.first() {
        return Err(format!(
            "{id} is still used ({} uses, first {} at {}); remove them first.",
            elsewhere.len(),
            first.document,
            first.pointer
        ));
    }
    Ok(Edit {
        label: format!("Delete {id}"),
        context: Context {
            editor,
            document: document.to_string(),
            pointer: None,
        },
        commands: own_text(document, uses)
            .map(|u| Command::Remove {
                document: u.document.clone(),
                pointer: u.pointer.clone(),
            })
            .chain([Command::Delete {
                document: document.to_string(),
            }])
            .collect(),
        merge: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn uses_of(id: &str, documents: &[(&str, Value)]) -> Vec<Use> {
        let mut uses = Vec::new();
        for (document, value) in documents {
            references::find(document, value, id, &mut uses);
        }
        uses
    }

    #[test]
    fn deleting_takes_the_elements_own_text_and_is_refused_while_used() {
        let text = json!({
            "unit.test.scout.name": "Scout",
            "unit.test.scout.description": "Looks around.",
            "unit.test.other.name": "Other",
        });
        let alone = uses_of(
            "unit.test.scout",
            &[
                ("units/test/scout.json", json!({"id": "unit.test.scout"})),
                ("text/en/units.json", text.clone()),
            ],
        );
        let edit = delete(
            "units/test/scout.json",
            "unit.test.scout",
            &alone,
            Kind::Units,
        )
        .expect("nothing else uses it");
        let mut removed: Vec<String> = edit
            .commands
            .iter()
            .filter_map(|c| match c {
                Command::Remove { pointer, .. } => Some(pointer.clone()),
                _ => None,
            })
            .collect();
        removed.sort();
        assert_eq!(
            removed,
            ["/unit.test.scout.description", "/unit.test.scout.name"]
        );
        assert!(
            matches!(edit.commands.last(), Some(Command::Delete { document }) if document == "units/test/scout.json")
        );

        let used = uses_of(
            "unit.test.scout",
            &[
                ("units/test/scout.json", json!({"id": "unit.test.scout"})),
                ("text/en/units.json", text),
                ("races/test.json", json!({"roster": ["unit.test.scout"]})),
            ],
        );
        let Err(refused) = delete(
            "units/test/scout.json",
            "unit.test.scout",
            &used,
            Kind::Units,
        ) else {
            panic!("the race uses it");
        };
        assert!(refused.contains("races/test.json"), "{refused}");
    }

    #[test]
    fn a_rename_is_refused_onto_a_taken_or_invalid_id() {
        let ids = vec!["unit.test.a".to_string(), "unit.test.b".to_string()];
        let none = |_: &str| None;
        assert!(
            rename(
                "u.json",
                "unit.test.a",
                "unit.test.b",
                &ids,
                &[],
                Kind::Units,
                none
            )
            .is_err()
        );
        assert!(
            rename(
                "u.json",
                "unit.test.a",
                "Not An Id",
                &ids,
                &[],
                Kind::Units,
                none
            )
            .is_err()
        );
        assert!(
            rename(
                "u.json",
                "unit.test.a",
                "unit.test.a",
                &ids,
                &[],
                Kind::Units,
                none
            )
            .is_err()
        );
        let edit = rename(
            "u.json",
            "unit.test.a",
            "unit.test.c",
            &ids,
            &[],
            Kind::Units,
            none,
        )
        .expect("a free id");
        assert_eq!(edit.label, "Rename unit.test.a to unit.test.c");
    }
}
