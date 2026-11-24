//! Effect graph layers (D113) compiled for the runtime: a checked graph becomes a
//! [`CookedGraph`] (WGSL kernels, spawners, renderers bound to pack entries), and the
//! graphs of one effect are linked (event-born layers to the parents that fire them) and
//! given the layers that time and anchor them. The cooker and the editor's live previews
//! both call [`cook_effect_graphs`], so a preview is what the game plays.

use crate::effects::seconds;
use canopy_assets::{
    BillboardMode, CookedChannel, CookedGraph, CookedParent, CookedRenderer, CookedSpawner,
    CookedTravel, EffectLayer, EventWhen,
};
use canopy_content::effects::{GraphLayer, LayerAnchor, VisualEffect};

/// The most particles an event-born layer instance may hold.
pub const MAX_CHILD_CAPACITY: u32 = 16384;
/// Speed assumed for distance events when sizing a child layer, metres a second.
const DISTANCE_SPEED: f32 = 25.0;

/// Resolves every event-born graph of one effect to its parent graph and channel, and
/// sizes it: each parent particle owns enough slots for the children of the events it
/// fires within one child lifetime. Returns a warning per graph that names no parent.
pub fn link_events(graphs: &mut [CookedGraph]) -> Vec<String> {
    let mut warnings = Vec::new();
    // Parents before children (chains of events): settle in passes.
    let mut done = vec![false; graphs.len()];
    for _ in 0..graphs.len() + 1 {
        for c in 0..graphs.len() {
            if done[c] {
                continue;
            }
            let Some((layer, event)) = graphs[c].listens.clone() else {
                done[c] = true;
                graphs[c].parent = None;
                continue;
            };
            let Some(p) = graphs
                .iter()
                .position(|g| g.id == layer)
                .filter(|&p| p != c)
            else {
                warnings.push(format!(
                    "{}: no layer `{layer}` to be born of",
                    graphs[c].id
                ));
                done[c] = true;
                continue;
            };
            if !done[p] {
                continue;
            }
            let Some(ch) = graphs[p].channels.iter().position(|ch| ch.node == event) else {
                warnings.push(format!(
                    "{}: layer `{layer}` has no Emit event node `{event}`",
                    graphs[c].id
                ));
                done[c] = true;
                continue;
            };
            let channel = &graphs[p].channels[ch];
            let life = graphs[c].max_life.max(0.01);
            let events = match channel.when {
                EventWhen::Death | EventWhen::Birth => 1.0,
                EventWhen::Interval => (life / channel.interval).ceil() + 1.0,
                EventWhen::Distance => (life * DISTANCE_SPEED / channel.interval).ceil() + 1.0,
                EventWhen::Step => (life * 60.0).ceil() + 1.0,
            };
            let per_event = channel.max_count.ceil().max(1.0);
            let parent_capacity = graphs[p].capacity.max(1);
            let per_parent = ((per_event * events).min(256.0) as u32)
                .clamp(1, (MAX_CHILD_CAPACITY / parent_capacity).max(1));
            graphs[c].capacity = parent_capacity * per_parent;
            graphs[c].parent = Some(CookedParent {
                graph: p as u32,
                channel: ch as u32,
                per_parent,
            });
            done[c] = true;
        }
    }
    warnings
}

/// Where and when a graph layer plays (an authored `GraphLayer` without its graph).
#[derive(Debug, Clone, PartialEq)]
pub struct GraphPlacement {
    pub id: String,
    /// Seconds after the event.
    pub start: f32,
    pub at_source: bool,
    pub follow: bool,
    pub offset: [f32; 3],
    pub sustain: bool,
    pub world: bool,
    pub travel: Option<CookedTravel>,
}

/// A graph layer compiled for the runtime (the cooker and the editor's live previews
/// share it, so a preview is what the game plays). `texture` finds an asset's image
/// entry in the pack; the asset ids it could not find come back beside the layer.
pub fn cook_graph(
    placement: GraphPlacement,
    graph: &canopy_fx::Graph,
    duration: f32,
    texture: impl Fn(&str) -> Option<String>,
) -> Result<(CookedGraph, Vec<String>), Vec<canopy_fx::Problem>> {
    let program = canopy_fx::check(graph)?;
    Ok(cook_program(placement, &program, &[], duration, texture))
}

/// [`cook_graph`] of a checked graph, with its renderer inputs re-routed by `overrides`
/// (the node editor's previews).
pub fn cook_program(
    placement: GraphPlacement,
    program: &canopy_fx::Program,
    overrides: &[canopy_fx::compile::Override],
    duration: f32,
    texture: impl Fn(&str) -> Option<String>,
) -> (CookedGraph, Vec<String>) {
    use canopy_fx::compile::{self, Blend, Mode, Spawner};
    let compiled = compile::compile(program, overrides);
    let mut missing = Vec::new();
    let renderers = compiled
        .renderers
        .iter()
        .map(|r| {
            let entry = r.texture.as_deref().and_then(&texture);
            if let Some(asset) = r.texture.as_ref().filter(|_| entry.is_none()) {
                missing.push(asset.clone());
            }
            CookedRenderer {
                texture: entry,
                mode: match r.mode {
                    Mode::Camera => BillboardMode::Camera,
                    Mode::Axis => BillboardMode::Axis,
                    Mode::Spheroid => BillboardMode::Spheroid,
                    Mode::Plane => BillboardMode::Plane,
                    Mode::Velocity => BillboardMode::Velocity,
                    Mode::Ribbon => BillboardMode::Ribbon,
                },
                additive: r.blend == Blend::Additive,
                distort: r.blend == Blend::Distort,
                soft: r.soft,
                flipbook: r.flipbook,
                crossfade: r.crossfade,
                core: r.core,
                ramp: r.ramp.clone(),
                softness: r.softness,
                aspect: r.aspect,
            }
        })
        .collect();
    let cooked = CookedGraph {
        id: placement.id,
        start: placement.start,
        at_source: placement.at_source,
        follow: placement.follow,
        offset: placement.offset,
        sustain: placement.sustain,
        world: placement.world,
        travel: placement.travel,
        track: None,
        capacity: compiled.capacity(duration),
        stride: compiled.stride,
        spawners: compiled
            .spawners
            .iter()
            .map(|s| match *s {
                Spawner::Burst { count, time, every } => {
                    CookedSpawner::Burst { count, time, every }
                }
                Spawner::Rate {
                    rate,
                    start,
                    duration,
                    curve: None,
                } => CookedSpawner::Rate {
                    rate,
                    start,
                    duration,
                },
                Spawner::Rate {
                    rate,
                    start,
                    duration,
                    curve: Some(curve),
                } => CookedSpawner::Curved {
                    rate,
                    start,
                    duration,
                    curve,
                },
            })
            .collect(),
        renderers,
        parameters: compiled.parameters,
        max_life: compiled.max_life,
        channels: compiled
            .channels
            .iter()
            .map(|c| CookedChannel {
                node: c.node.clone(),
                when: match c.when {
                    compile::When::Death => EventWhen::Death,
                    compile::When::Birth => EventWhen::Birth,
                    compile::When::Interval => EventWhen::Interval,
                    compile::When::Distance => EventWhen::Distance,
                    compile::When::Step => EventWhen::Step,
                },
                interval: c.interval,
                max_count: c.max_count,
            })
            .collect(),
        listens: compiled
            .parent
            .as_ref()
            .map(|p| (p.layer.clone(), p.event.clone())),
        parent: None,
        wgsl: compiled.wgsl,
    };
    (cooked, missing)
}

/// An effect's graph layers, compiled and linked, with the layers that time and anchor
/// the graphs not born of events, and what went wrong (each problem starts with its
/// layer's id).
#[derive(Debug, Clone, Default)]
pub struct EffectGraphs {
    pub graphs: Vec<CookedGraph>,
    pub layers: Vec<EffectLayer>,
    pub problems: Vec<String>,
}

/// Where and when graph layer `g` of an effect plays.
fn placement(g: &GraphLayer, id: String) -> GraphPlacement {
    GraphPlacement {
        id,
        start: seconds(g.start_tick),
        at_source: g.anchor == LayerAnchor::Source,
        follow: g.follow.unwrap_or(true),
        offset: g
            .offset
            .as_ref()
            .map_or([0.0; 3], |o| [o.x as f32, o.y as f32, o.z as f32]),
        sustain: g.sustain,
        world: g.space == canopy_content::effects::EmitterSpace::World,
        travel: g.travel.as_ref().map(|t| CookedTravel {
            duration: seconds(t.duration_ticks.max(1)),
            arc: t.arc_height.unwrap_or(0.0) as f32,
        }),
    }
}

/// Compiles `effect`'s enabled graph layers, each with the hidden parts it needs
/// (`canopy_fx::flow::parts`); `texture` finds an asset's image entry in the pack. A
/// layer whose graph has problems is left out, its problems reported (the content check
/// reports them too).
pub fn cook_effect_graphs(
    effect: &VisualEffect,
    texture: impl Fn(&str) -> Option<String>,
    model: impl Fn(&str, u32) -> Option<String>,
) -> EffectGraphs {
    let _span = tracing::info_span!("cook_effect_graphs").entered();
    let duration = seconds(effect.duration_ticks.max(1));
    let mut out = EffectGraphs::default();
    for g in effect.graphs.iter().filter(|g| g.enabled) {
        for (id, part) in canopy_fx::flow::parts(&g.id, &g.graph) {
            match cook_graph(placement(g, id), &part, duration, &texture) {
                Ok((mut cooked, missing)) => {
                    out.problems.extend(
                        missing
                            .into_iter()
                            .map(|asset| format!("{}: no image in asset {asset}", g.id)),
                    );
                    match canopy_fx::track::track(&part) {
                        Ok(track) => {
                            cooked.track =
                                track.map(|t| models(t, &model, &mut out.problems, &g.id))
                        }
                        Err(problems) => out
                            .problems
                            .extend(problems.into_iter().map(|p| format!("{}: {p}", g.id))),
                    }
                    out.graphs.push(cooked);
                }
                Err(problems) => out
                    .problems
                    .extend(problems.into_iter().map(|p| format!("{}: {p}", g.id))),
            }
        }
    }
    out.problems.extend(link_events(&mut out.graphs));
    // Each graph gets a layer of its own, so cues time and anchor it as any layer;
    // event-born graphs are stepped by their parent's instance instead.
    out.layers = out
        .graphs
        .iter()
        .enumerate()
        .filter(|(_, g)| g.listens.is_none())
        .map(|(i, g)| EffectLayer::for_graph(i as u32, g, duration))
        .collect();
    out
}

/// `track` with its Mesh outputs' asset ids turned into pack entries.
fn models(
    mut track: canopy_fx::track::Track,
    model: impl Fn(&str, u32) -> Option<String>,
    problems: &mut Vec<String>,
    layer: &str,
) -> canopy_fx::track::Track {
    for output in &mut track.outputs {
        if let canopy_fx::track::Output::Mesh {
            model: asset,
            index,
            ..
        } = output
        {
            match model(asset, *index) {
                Some(entry) => *asset = entry,
                None => problems.push(format!("{layer}: no model in asset {asset}")),
            }
        }
    }
    track
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(id: &str, capacity: u32, max_life: f32) -> CookedGraph {
        CookedGraph {
            id: id.into(),
            start: 0.0,
            at_source: false,
            follow: true,
            offset: [0.0; 3],
            sustain: false,
            world: false,
            travel: None,
            track: None,
            wgsl: String::new(),
            stride: 4,
            capacity,
            spawners: Vec::new(),
            renderers: Vec::new(),
            parameters: Vec::new(),
            max_life,
            channels: Vec::new(),
            listens: None,
            parent: None,
        }
    }

    #[test]
    fn event_born_layers_link_to_their_parents_and_are_sized_by_them() {
        let mut rocket = graph("rocket", 10, 1.0);
        rocket.channels = vec![
            CookedChannel {
                node: "pop".into(),
                when: EventWhen::Death,
                interval: 0.1,
                max_count: 20.0,
            },
            CookedChannel {
                node: "trail".into(),
                when: EventWhen::Interval,
                interval: 0.1,
                max_count: 1.0,
            },
        ];
        let mut sparks = graph("sparks", 0, 0.5);
        sparks.listens = Some(("rocket".into(), "pop".into()));
        let mut trail = graph("trail", 0, 0.45);
        trail.listens = Some(("rocket".into(), "trail".into()));
        // A grandchild: the trail's puffs pop when they die.
        let mut puffs = graph("puffs", 0, 0.2);
        puffs.listens = Some(("trail".into(), "nothing".into()));
        let mut orphan = graph("orphan", 0, 0.2);
        orphan.listens = Some(("nowhere".into(), "pop".into()));
        // Children before their parent still link.
        let mut graphs = vec![sparks, trail, rocket, puffs, orphan];
        let warnings = link_events(&mut graphs);
        let sparks = &graphs[0];
        assert_eq!(
            sparks.parent,
            Some(CookedParent {
                graph: 2,
                channel: 0,
                per_parent: 20
            })
        );
        assert_eq!(sparks.capacity, 200);
        // A puff every 0.1 s living 0.45 s: five alive per rocket, and one more.
        let trail = &graphs[1];
        assert_eq!(
            trail.parent.map(|p| (p.channel, p.per_parent)),
            Some((1, 6))
        );
        assert_eq!(trail.capacity, 60);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(graphs[3].parent.is_none() && graphs[4].parent.is_none());
    }
}
