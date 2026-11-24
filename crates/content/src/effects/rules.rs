//! The rules an effect file keeps on its own: unique ids, positive lengths, and every
//! layer a graph of authoring nodes (D115) that compiles, its CPU-played part included.
//! What effects name in other documents (textures, models, sound events) is checked with
//! those documents (`crate::abilities::publication`, `crate::registry`).

use super::Effect;
use crate::error::Error;
use std::collections::BTreeSet;

/// Checks every effect; reports each problem once, attributed to the effect or layer.
/// `files` maps effect ids to the file that authored them; errors name it.
pub(crate) fn check(
    effects: &[Effect],
    files: &std::collections::BTreeMap<String, String>,
    errors: &mut Vec<Error>,
) {
    let mut ids = BTreeSet::new();
    for effect in effects {
        let at = effect.id.as_str();
        let file = files.get(at).map_or("effects", String::as_str);
        let mut fail = |location: &str, message: &str| {
            errors.push(Error::new(file, location, message));
        };
        if !ids.insert(at) {
            fail(at, "Duplicate effect ID");
        }
        if !at.starts_with("effect.") {
            fail(at, "Effect IDs must start with effect.");
        }
        if effect.duration_ticks == 0 {
            fail(at, "Effect duration must be positive");
        }
        let mut layer_ids = BTreeSet::new();
        for layer in &effect.layers {
            if !layer_ids.insert(layer.id.as_str()) {
                fail(at, "Layer IDs must be unique");
            }
            let location = format!("{at}/layers/{}", layer.id);
            if layer.travel.as_ref().is_some_and(|t| t.duration_ticks == 0) {
                fail(&location, "A travel takes some time");
            }
            // Layers are authored in the effect nodes (D115): a Spawner and what follows;
            // the compiler's primitives are not authoring nodes.
            if !canopy_fx::flow::is_flow(&layer.graph) {
                fail(&location, "A layer starts with a Spawner node");
                continue;
            }
            let problems = canopy_fx::check(&layer.graph)
                .err()
                .into_iter()
                .chain(canopy_fx::track::track(&layer.graph).err())
                .flatten();
            for problem in problems {
                fail(&location, &problem.to_string());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn effect(id: &str, layers: serde_json::Value) -> Effect {
        serde_json::from_value(json!({"id": id, "name": " Glow ", "durationTicks": 10,
            "layers": layers}))
        .unwrap()
    }

    fn messages(effects: &[Effect]) -> Vec<String> {
        let mut errors = Vec::new();
        check(effects, &std::collections::BTreeMap::new(), &mut errors);
        errors.into_iter().map(|e| e.message).collect()
    }

    #[test]
    fn effects_have_their_own_ids_and_layers_compile() {
        let glow = json!({"id": "a", "graph": {"nodes": [{"id": "s", "kind": "spawner"}]}});
        let first = effect("effect.test.glow", json!([glow, glow]));
        assert_eq!(first.name, "Glow");
        assert!(!first.looping);
        assert_eq!(
            messages(&[
                first,
                effect("effect.test.glow", json!([])),
                effect("spark.test", json!([]))
            ]),
            [
                "Layer IDs must be unique",
                "Duplicate effect ID",
                "Effect IDs must start with effect."
            ]
        );
        // A primitive is no authoring node; a CPU-played layer takes no forces.
        let primitive = json!({"id": "p", "graph": {"nodes": [{"id": "b", "kind": "burst"}]}});
        let light = json!({"id": "l", "graph": {"nodes": [
            {"id": "s", "kind": "spawner"}, {"id": "f", "kind": "physics"}, {"id": "l", "kind": "light"}
        ], "wires": [{"from": "s.out", "to": "f.in"}, {"from": "f.out", "to": "l.in"}]}});
        let found = messages(&[effect("effect.test.bad", json!([primitive, light]))]);
        assert_eq!(found[0], "A layer starts with a Spawner node");
        assert!(
            found[1].contains("cannot go in a layer with a Light"),
            "{found:?}"
        );
    }
}
