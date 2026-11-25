//! Layers the CPU plays: a chain ending in a Light, a Mesh or a Sound. Lights go into the
//! frame's light list, models are drawn as actors and sounds are heard, so these sinks
//! need each particle on the CPU, not in the GPU's pool. The chain is the same as any
//! layer's (D115): the Spawner's births and lives, the Shape's offset and what it
//! follows, a Path, Size over life, Colour over life and Spin. Particles of such a layer
//! are evaluated in closed form at any age, so a seek shows the same thing; ranges take
//! their middle, since these particles have no random stream of their own.
//!
//! A layer with a Light, Mesh or Sound may hold only those nodes; its Billboards and
//! Ribbons, if any, still draw on the GPU from the same chain.

use crate::{
    Graph, Node, Problem, Value, Wire,
    compile::{RATE_SAMPLES, Spawner},
    flow::{self, Default, Kind},
    graph::{self, CurveKey},
};
use serde::{Deserialize, Serialize};

/// What a CPU particle does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Output {
    /// A point light: colour × alpha × strength, reach the particle's size.
    Light { strength: f32 },
    /// A model scaled by the size, tinted by the colour (alpha: opacity).
    Mesh {
        /// The model's asset id and which of its models (the cooker turns them into a
        /// pack entry).
        model: String,
        index: u32,
        /// Euler XYZ, radians.
        rotation: [f32; 3],
        clip: Option<String>,
        speed: f32,
        looping: bool,
        /// Turned along its travel instead of by its rotation and spin.
        travel: bool,
    },
    /// A sound event played as each particle is born.
    Sound { sound: String },
}

/// Where a particle stands as it lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Follow {
    /// Where the emitter was when it was born.
    None,
    /// With the emitter as it moves.
    Emitter,
    /// With the cue's target.
    Target,
}

/// An end of a Path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Anchor {
    Emitter,
    Caster,
    Target,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Path {
    pub from: Anchor,
    pub from_offset: [f32; 3],
    pub to: Anchor,
    pub to_offset: [f32; 3],
    pub progress: Curve,
    pub arc: f32,
}

/// A curve key as the pack stores it: position, values, and the incoming and outgoing
/// tangents.
pub type PackedKey = (f64, Vec<f64>, Option<Vec<f64>>, Option<Vec<f64>>);

/// A curve as the pack stores it (the graph's own form skips absent tangents, which a
/// packed table cannot).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Curve {
    pub keys: Vec<PackedKey>,
}

impl Curve {
    pub fn sample(&self, t: f64) -> Vec<f64> {
        graph::Curve::from(self).sample(t)
    }
}

impl From<graph::Curve> for Curve {
    fn from(c: graph::Curve) -> Self {
        Self {
            keys: c
                .keys
                .into_iter()
                .map(|k| (k.t, k.v, k.tangent_in, k.tangent_out))
                .collect(),
        }
    }
}

impl From<&Curve> for graph::Curve {
    fn from(c: &Curve) -> Self {
        Self {
            keys: c
                .keys
                .iter()
                .map(|(t, v, i, o)| CurveKey {
                    t: *t,
                    v: v.clone(),
                    tangent_in: i.clone(),
                    tangent_out: o.clone(),
                })
                .collect(),
        }
    }
}

/// A number over a particle's life: fixed, or a curve of its life share, or a curve
/// repeating every `period` seconds of its age (or of the effect's time, when `effect`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Scalar {
    Fixed(f32),
    OverLife(Curve),
    OverTime {
        curve: Curve,
        period: f32,
        effect: bool,
    },
}

impl Scalar {
    fn at(&self, life: f32, age: f32, time: f32) -> f32 {
        match self {
            Scalar::Fixed(v) => *v,
            Scalar::OverLife(c) => first(c, life),
            Scalar::OverTime {
                curve,
                period,
                effect,
            } => {
                let clock = if *effect { time } else { age };
                first(curve, (clock / period.max(1e-3)).fract())
            }
        }
    }
}

fn first(c: &Curve, t: f32) -> f32 {
    c.sample(f64::from(t)).first().copied().unwrap_or(0.0) as f32
}

/// A layer the CPU plays.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub spawners: Vec<Spawner>,
    /// Seconds each particle lives (the middle of its range).
    pub life: f32,
    /// Particles end with the effect, fading out over `fade` seconds (0: at once).
    pub ends_with_effect: bool,
    pub fade: f32,
    pub offset: [f32; 3],
    pub follow: Follow,
    pub path: Option<Path>,
    pub size: Scalar,
    pub size_curve: Curve,
    /// Colour and alpha over life (linear, HDR).
    pub gradient: Curve,
    pub brightness: Scalar,
    pub opacity: Scalar,
    /// Hue, saturation and value shift.
    pub shift: [f32; 3],
    pub team: bool,
    /// Degrees, and degrees a second.
    pub angle: f32,
    pub spin: f32,
    pub outputs: Vec<Output>,
}

/// What the runtime knows of a cue when it evaluates a particle, in the emitter's space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ends {
    /// Where the emitter is now, and where it was when the particle was born.
    pub carrier: [f32; 3],
    pub born_at: [f32; 3],
    pub source: [f32; 3],
    pub target: [f32; 3],
    pub team: [f32; 3],
    /// Seconds since the effect started.
    pub time: f32,
}

/// One particle at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    /// In the emitter's space.
    pub position: [f32; 3],
    /// Which way it is moving (a Path's direction; zero when it stands).
    pub heading: [f32; 3],
    pub size: f32,
    pub colour: [f32; 4],
    /// Radians.
    pub rotation: f32,
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

impl Track {
    /// The longest a particle shows, seconds (with its fade).
    pub fn max_life(&self) -> f32 {
        self.life + self.fade
    }

    /// A particle `age` seconds old; `fading` is how far it has faded out with the effect
    /// (0–1).
    pub fn sample(&self, age: f32, fading: f32, ends: &Ends) -> Sample {
        let life = (age / self.life.max(1e-6)).clamp(0.0, 1.0);
        let anchor = |a: Anchor| match a {
            Anchor::Emitter => ends.carrier,
            Anchor::Caster => ends.source,
            Anchor::Target => ends.target,
        };
        let base = match self.follow {
            Follow::None => ends.born_at,
            Follow::Emitter => ends.carrier,
            Follow::Target => ends.target,
        };
        let (position, heading) = match &self.path {
            Some(p) => {
                let a = add(anchor(p.from), p.from_offset);
                let b = add(anchor(p.to), p.to_offset);
                let at = |l: f32| {
                    let t = first(&p.progress, l);
                    let mut x: [f32; 3] = std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
                    x[1] += 4.0 * p.arc * t * (1.0 - t);
                    x
                };
                let (now, ahead) = (at(life), at((life + 0.01).min(1.0)));
                let behind = at((life - 0.01).max(0.0));
                (now, std::array::from_fn(|i| ahead[i] - behind[i]))
            }
            None => (add(base, self.offset), [0.0; 3]),
        };
        let size = self.size.at(life, age, ends.time) * first(&self.size_curve, life);
        let g = self.gradient.sample(f64::from(life));
        let channel = |i: usize| g.get(i).copied().unwrap_or(1.0) as f32;
        let b = self.brightness.at(life, age, ends.time);
        let mut colour = [
            channel(0) * b,
            channel(1) * b,
            channel(2) * b,
            channel(3) * b,
        ];
        if self.team {
            for (c, t) in colour.iter_mut().zip(ends.team) {
                *c *= t;
            }
        }
        if self.shift.iter().any(|&s| s != 0.0) {
            let [r, g, b] = shifted([colour[0], colour[1], colour[2]], self.shift);
            colour = [r, g, b, colour[3]];
        }
        colour[3] *= self.opacity.at(life, age, ends.time) * (1.0 - fading.clamp(0.0, 1.0));
        Sample {
            position,
            heading,
            size,
            colour,
            rotation: (self.angle + self.spin * age).to_radians(),
        }
    }
}

/// `rgb` shifted in hue, saturation and value (as `hsv_shift` in the prelude).
fn shifted(rgb: [f32; 3], shift: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = rgb;
    let hi = r.max(g).max(b);
    let lo = r.min(g).min(b);
    let d = hi - lo;
    let mut h = 0.0;
    if d > 1e-6 {
        h = if hi == r {
            (g - b) / d
        } else if hi == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        h = (h / 6.0).rem_euclid(1.0);
    }
    let s = if hi > 1e-6 { d / hi } else { 0.0 };
    let (h, s, v) = (
        (h + shift[0]).rem_euclid(1.0),
        (s + shift[1]).clamp(0.0, 1.0),
        (hi + shift[2]).max(0.0),
    );
    let k = [1.0, 2.0 / 3.0, 1.0 / 3.0];
    std::array::from_fn(|i| {
        let p = (((h + k[i]).fract()) * 6.0 - 3.0).abs();
        v * (1.0 + ((p - 1.0).clamp(0.0, 1.0) - 1.0) * s)
    })
}

/// The kinds a CPU layer may hold.
const PLAYED: &[&str] = &[
    "spawner",
    "shape",
    "path",
    "sizeOverLife",
    "colourOverLife",
    "spin",
    "light",
    "mesh",
    "sound",
    "billboard",
    "ribbon",
    "randomRange",
    "curveOverLife",
    "curveOverTime",
    "gradientOverLife",
];

/// Whether a layer ends in a Light, a Mesh or a Sound.
pub fn is_track(graph: &Graph) -> bool {
    graph
        .nodes
        .iter()
        .any(|n| matches!(n.kind.as_str(), "light" | "mesh" | "sound"))
}

/// The CPU side of a layer with a Light, Mesh or Sound, `None` for any other layer.
pub fn track(graph: &Graph) -> Result<Option<Track>, Vec<Problem>> {
    if !is_track(graph) {
        return Ok(None);
    }
    let mut problems = Vec::new();
    for n in &graph.nodes {
        if !PLAYED.contains(&n.kind.as_str()) {
            let title = flow::find(&n.kind).map_or(n.kind.as_str(), |d| d.title);
            problems.push(Problem {
                node: Some(n.id.clone()),
                pin: None,
                message: format!(
                    "{title} cannot go in a layer with a Light, Mesh or Sound (the CPU plays it)"
                ),
            });
        }
    }
    let reader = Reader { graph };
    let node = |kind: &str| graph.nodes.iter().find(|n| n.kind == kind);
    let Some(spawner) = node("spawner") else {
        problems.push(Problem {
            node: None,
            pin: None,
            message: "A layer needs exactly one Spawner".into(),
        });
        return Err(problems);
    };
    let spawners = match reader.text(spawner, "mode").as_str() {
        "event" => {
            problems.push(Problem {
                node: Some(spawner.id.clone()),
                pin: Some("mode".into()),
                message: "A layer with a Light, Mesh or Sound cannot be born of events".into(),
            });
            Vec::new()
        }
        "stream" => vec![Spawner::Rate {
            rate: reader.number(spawner, "rate") as f32,
            start: reader.number(spawner, "delay") as f32,
            duration: reader.number(spawner, "duration") as f32,
            curve: reader.given(spawner, "rateCurve").map(|_| {
                let c = reader.curve(spawner, "rateCurve");
                std::array::from_fn(|i| {
                    let u = i as f64 / (RATE_SAMPLES - 1) as f64;
                    c.sample(u).first().copied().unwrap_or(1.0).max(0.0) as f32
                })
            }),
        }],
        _ => vec![Spawner::Burst {
            count: reader.number(spawner, "count") as f32,
            time: reader.number(spawner, "time") as f32,
            every: reader.number(spawner, "every") as f32,
        }],
    };
    if !problems.is_empty() {
        return Err(problems);
    }
    let shape = node("shape");
    let offset = shape.map_or([0.0; 3], |s| reader.vector(s, "offset"));
    let follow = match shape.map(|s| reader.text(s, "follow")).as_deref() {
        Some("emitter") | Some("parent") => Follow::Emitter,
        Some("target") => Follow::Target,
        _ => Follow::None,
    };
    let anchor = |text: &str| match text {
        "caster" => Anchor::Caster,
        "target" => Anchor::Target,
        _ => Anchor::Emitter,
    };
    let path = node("path").map(|p| Path {
        from: anchor(&reader.text(p, "from")),
        from_offset: reader.vector(p, "fromOffset"),
        to: anchor(&reader.text(p, "to")),
        to_offset: reader.vector(p, "toOffset"),
        progress: reader.curve(p, "progress"),
        arc: reader.number(p, "arc") as f32,
    });
    let size = node("sizeOverLife");
    let colour = node("colourOverLife");
    let spin = node("spin");
    let outputs = graph
        .nodes
        .iter()
        .filter_map(|n| match n.kind.as_str() {
            "light" => Some(Output::Light {
                strength: reader.number(n, "strength") as f32,
            }),
            "mesh" => Some(Output::Mesh {
                model: reader.text(n, "model"),
                index: reader.number(n, "index").max(1.0) as u32,
                rotation: reader.vector(n, "rotation").map(f32::to_radians),
                clip: Some(reader.text(n, "clip")).filter(|c| !c.is_empty()),
                speed: reader.number(n, "speed") as f32,
                looping: reader.text(n, "loop") == "on",
                travel: reader.text(n, "facing") == "travel",
            }),
            "sound" => Some(Output::Sound {
                sound: reader.text(n, "sound"),
            }),
            _ => None,
        })
        .collect();
    let ends = reader.text(spawner, "ends") == "effect";
    Ok(Some(Track {
        spawners,
        life: reader.middle(spawner, "life"),
        ends_with_effect: ends,
        fade: if ends {
            reader.number(spawner, "fade") as f32
        } else {
            0.0
        },
        offset,
        follow,
        path,
        size: size.map_or(Scalar::Fixed(0.3), |s| reader.scalar(s, "size")),
        size_curve: size.map_or_else(flat, |s| reader.curve(s, "curve")),
        gradient: colour.map_or_else(white, |c| reader.curve(c, "gradient")),
        brightness: colour.map_or(Scalar::Fixed(1.0), |c| reader.scalar(c, "brightness")),
        opacity: colour.map_or(Scalar::Fixed(1.0), |c| reader.scalar(c, "opacity")),
        shift: colour.map_or([0.0; 3], |c| reader.vector(c, "shift")),
        team: colour.is_some_and(|c| reader.text(c, "team") == "on"),
        angle: spin.map_or(0.0, |s| reader.middle(s, "angle")),
        spin: spin.map_or(0.0, |s| reader.middle(s, "speed")),
        outputs,
    }))
}

fn flat() -> Curve {
    Curve {
        keys: vec![(0.0, vec![1.0], None, None), (1.0, vec![1.0], None, None)],
    }
}

fn white() -> Curve {
    Curve {
        keys: vec![
            (0.0, vec![1.0; 4], None, None),
            (1.0, vec![1.0; 4], None, None),
        ],
    }
}

/// Settings of authoring nodes as the CPU reads them: given, wired from a value node, or
/// the node's default.
struct Reader<'g> {
    graph: &'g Graph,
}

impl Reader<'_> {
    fn given<'n>(&self, node: &'n Node, name: &str) -> Option<&'n Value> {
        node.inputs.get(name)
    }

    fn default(&self, node: &Node, name: &str) -> Option<Default> {
        flow::find(&node.kind)
            .and_then(|d| d.settings.iter().find(|s| s.name == name))
            .map(|s| s.default)
    }

    fn numbers(&self, node: &Node, name: &str) -> Vec<f64> {
        match self.given(node, name) {
            Some(Value::Number(n)) => vec![*n],
            Some(Value::Vector(v)) => v.clone(),
            _ => match self.default(node, name) {
                Some(Default::Number(n)) => vec![n],
                Some(Default::Numbers(n)) => n.to_vec(),
                _ => vec![0.0],
            },
        }
    }

    fn number(&self, node: &Node, name: &str) -> f64 {
        self.numbers(node, name).first().copied().unwrap_or(0.0)
    }

    fn middle(&self, node: &Node, name: &str) -> f32 {
        let n = self.numbers(node, name);
        let (a, b) = (
            n.first().copied().unwrap_or(0.0),
            n.get(1)
                .copied()
                .unwrap_or(n.first().copied().unwrap_or(0.0)),
        );
        ((a + b) * 0.5) as f32
    }

    fn vector(&self, node: &Node, name: &str) -> [f32; 3] {
        let n = self.numbers(node, name);
        std::array::from_fn(|i| n.get(i).copied().unwrap_or(0.0) as f32)
    }

    fn text(&self, node: &Node, name: &str) -> String {
        match self.given(node, name) {
            Some(Value::Text(t)) => t.clone(),
            _ => match self.default(node, name) {
                Some(Default::Text(t)) => t.to_owned(),
                _ => String::new(),
            },
        }
    }

    fn curve(&self, node: &Node, name: &str) -> Curve {
        if let Some(Value::Curve(c)) = self.given(node, name) {
            return c.clone().into();
        }
        match self.default(node, name) {
            Some(Default::Keys(keys)) => Curve {
                keys: keys
                    .iter()
                    .map(|(t, v)| (*t, v.to_vec(), None, None))
                    .collect(),
            },
            _ => flat(),
        }
    }

    /// A range setting, or the value node wired to it.
    fn scalar(&self, node: &Node, name: &str) -> Scalar {
        let to = format!("{}.{name}", node.id);
        let wired = self
            .graph
            .wires
            .iter()
            .find(|w| w.to == to)
            .and_then(|w| Wire::split(&w.from))
            .and_then(|(id, _)| self.graph.nodes.iter().find(|n| n.id == id));
        match wired {
            Some(v) => match v.kind.as_str() {
                "curveOverLife" => Scalar::OverLife(self.curve(v, "curve")),
                "curveOverTime" => Scalar::OverTime {
                    curve: self.curve(v, "curve"),
                    period: self.number(v, "period") as f32,
                    effect: self.text(v, "clock") == "effect",
                },
                "randomRange" => {
                    let (a, b) = (self.numbers(v, "min"), self.numbers(v, "max"));
                    let mid = (a.first().copied().unwrap_or(0.0)
                        + b.first().copied().unwrap_or(0.0))
                        * 0.5;
                    Scalar::Fixed(mid as f32)
                }
                _ => Scalar::Fixed(1.0),
            },
            None => match flow::find(&node.kind)
                .and_then(|d| d.settings.iter().find(|s| s.name == name))
                .map(|s| s.kind)
            {
                Some(Kind::Range) => Scalar::Fixed(self.middle(node, name)),
                _ => Scalar::Fixed(self.number(node, name) as f32),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(json: &str) -> Graph {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn a_light_layer_plays_its_chain_on_the_cpu() {
        let g = graph(
            r##"{"nodes": [
              {"id": "s", "kind": "spawner", "inputs": {"count": 1, "life": [2, 2]}},
              {"id": "at", "kind": "shape", "inputs": {"shape": "point", "offset": [0, 1.5, 0]}},
              {"id": "size", "kind": "sizeOverLife", "inputs": {"size": [6, 6]}},
              {"id": "c", "kind": "colourOverLife", "inputs": {"gradient": {"keys": [
                {"t": 0, "v": [1, 0.5, 0, 0]}, {"t": 0.5, "v": [1, 0.5, 0, 1]}, {"t": 1, "v": [1, 0.5, 0, 0]}]}}},
              {"id": "l", "kind": "light", "inputs": {"strength": 30}}
            ], "wires": [
              {"from": "s.out", "to": "at.in"}, {"from": "at.out", "to": "size.in"},
              {"from": "size.out", "to": "c.in"}, {"from": "c.out", "to": "l.in"}
            ]}"##,
        );
        let t = track(&g).unwrap().expect("a track");
        assert_eq!(t.outputs, vec![Output::Light { strength: 30.0 }]);
        let ends = Ends {
            carrier: [0.0; 3],
            born_at: [2.0, 0.0, 0.0],
            source: [0.0; 3],
            target: [0.0; 3],
            team: [1.0; 3],
            time: 1.0,
        };
        let mid = t.sample(1.0, 0.0, &ends);
        assert_eq!(mid.position, [2.0, 1.5, 0.0]);
        assert_eq!(mid.size, 6.0);
        assert!((mid.colour[3] - 1.0).abs() < 1e-6);
        assert!(t.sample(0.0, 0.0, &ends).colour[3] < 1e-6);
    }

    #[test]
    fn a_cpu_layer_refuses_nodes_it_cannot_play() {
        let g = graph(
            r##"{"nodes": [
              {"id": "s", "kind": "spawner"},
              {"id": "p", "kind": "physics"},
              {"id": "l", "kind": "sound", "inputs": {"sound": "sound.test.boom"}}
            ], "wires": [{"from": "s.out", "to": "p.in"}, {"from": "p.out", "to": "l.in"}]}"##,
        );
        let problems = track(&g).unwrap_err();
        assert_eq!(problems[0].node.as_deref(), Some("p"));
    }
}
