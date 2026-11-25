//! The authoring nodes' table: each node's settings and defaults, and the function that
//! expands it into primitives.

use super::{
    Default, Flow, FlowDef, Group, Kind, Setting, appearance, draw, events, motion, spawn,
};

const fn range(name: &'static str, d: &'static [f64]) -> Setting {
    Setting {
        name,
        kind: Kind::Range,
        default: Default::Numbers(d),
        wired: true,
    }
}
const fn number(name: &'static str, d: f64) -> Setting {
    Setting {
        name,
        kind: Kind::Number,
        default: Default::Number(d),
        wired: false,
    }
}
const fn vector(name: &'static str, d: &'static [f64]) -> Setting {
    Setting {
        name,
        kind: Kind::Vector,
        default: Default::Numbers(d),
        wired: true,
    }
}
const fn choice(name: &'static str, d: &'static str, c: &'static [&'static str]) -> Setting {
    Setting {
        name,
        kind: Kind::Choice(c),
        default: Default::Text(d),
        wired: false,
    }
}
const fn text(name: &'static str, d: &'static str) -> Setting {
    Setting {
        name,
        kind: Kind::Text,
        default: Default::Text(d),
        wired: false,
    }
}
const fn curve(name: &'static str, k: &'static [(f64, &'static [f64])]) -> Setting {
    Setting {
        name,
        kind: Kind::Curve,
        default: Default::Keys(k),
        wired: true,
    }
}
const fn gradient(name: &'static str, k: &'static [(f64, &'static [f64])]) -> Setting {
    Setting {
        name,
        kind: Kind::Gradient,
        default: Default::Keys(k),
        wired: true,
    }
}

const FADE_IN_OUT: &[(f64, &[f64])] = &[(0.0, &[0.0]), (0.2, &[1.0]), (1.0, &[0.0])];
const WHITE_FADE: &[(f64, &[f64])] = &[
    (0.0, &[1.0, 1.0, 1.0, 0.0]),
    (0.15, &[1.0, 1.0, 1.0, 1.0]),
    (1.0, &[1.0, 1.0, 1.0, 0.0]),
];
/// A flat curve at 1.
pub(super) const FLAT: &[(f64, &[f64])] = &[(0.0, &[1.0]), (1.0, &[1.0])];
const LINEAR: &[(f64, &[f64])] = &[(0.0, &[0.0]), (1.0, &[1.0])];
const NONE: &[(f64, &[f64])] = &[(0.0, &[0.0]), (1.0, &[0.0])];
const WHITE: &[(f64, &[f64])] = &[(0.0, &[1.0, 1.0, 1.0, 1.0]), (1.0, &[1.0, 1.0, 1.0, 1.0])];

/// The authoring nodes.
pub static NODES: &[FlowDef] = &[
    FlowDef {
        kind: "spawner",
        title: "Spawner",
        group: Group::Spawn,
        flow: Flow::Source,
        expand: Some(spawn::spawner),
        settings: &[
            choice("mode", "burst", &["burst", "stream", "event"]),
            range("life", &[1.0, 1.0]),
            number("count", 10.0),
            number("time", 0.0),
            number("every", 0.0),
            number("rate", 20.0),
            number("delay", 0.0),
            number("duration", 0.0),
            text("layer", ""),
            text("event", ""),
            number("spray", 0.0),
            Setting {
                name: "rateCurve",
                kind: Kind::Curve,
                default: Default::Keys(FLAT),
                wired: false,
            },
            choice("ends", "life", &["life", "effect"]),
            number("fade", 0.0),
            number("limit", 0.0),
        ],
        help: "Births and lives: a burst of `count` at `time` (again every `every` seconds while the effect plays, unless 0); a stream of `rate` a second after `delay` for `duration` (0: while the effect plays), times `rateCurve` over that span (a spray that tapers off); or at another layer's Emit, one per event or, with `spray` seconds, a stream of `rate` a second from each event for that long. Each particle lives `life` seconds, or `ends` with the effect, fading out over `fade` seconds. A `limit` above 0 keeps no more than that many alive: each birth past it takes the oldest's place.",
    },
    FlowDef {
        kind: "shape",
        title: "Shape",
        group: Group::Birth,
        flow: Flow::Through,
        expand: Some(spawn::shape),
        settings: &[
            choice(
                "shape",
                "sphere",
                &[
                    "point",
                    "sphere",
                    "disc",
                    "ring",
                    "cylinder",
                    "box",
                    "ellipsoid",
                ],
            ),
            number("radius", 1.0),
            number("inner", 0.0),
            number("height", 0.0),
            vector("size", &[1.0, 1.0, 1.0]),
            choice("fill", "volume", &["volume", "surface"]),
            vector("offset", &[0.0, 0.0, 0.0]),
            choice("follow", "none", &["none", "parent", "emitter", "target"]),
        ],
        help: "Where particles start: a point, inside or on a sphere, a disc, a ring, a cylinder, a box, or an ellipsoid (a sphere of `radius` scaled by `size`), at `offset` from the emitter (or the event); `follow` keeps them there as the parent particle (dying with it), the emitter or the target moves.",
    },
    FlowDef {
        kind: "launch",
        title: "Launch",
        group: Group::Birth,
        flow: Flow::Through,
        expand: Some(spawn::launch),
        settings: &[
            choice(
                "direction",
                "outward",
                &["outward", "up", "axis", "cone", "cap", "random"],
            ),
            vector("axis", &[0.0, 1.0, 0.0]),
            number("angle", 30.0),
            number("inner", 0.0),
            range("speed", &[2.0, 4.0]),
            number("inherit", 0.0),
        ],
        help: "Start velocity: outward from the shape, up, along `axis`, in a cone of `angle` degrees around it, evenly over the cap of the sphere between `inner` and `angle` degrees (each the cone's full opening), or random; `speed` metres a second; `inherit` the share of the parent particle's velocity (or, for particles not born of events, of the emitter's).",
    },
    FlowDef {
        kind: "physics",
        title: "Physics",
        group: Group::Motion,
        flow: Flow::Through,
        expand: Some(motion::physics),
        settings: &[
            vector("gravity", &[0.0, 0.0, 0.0]),
            number("drag", 0.0),
            vector("wind", &[0.0, 0.0, 0.0]),
            choice("dragGravity", "on", &["on", "off"]),
        ],
        help: "Gravity (metres a second², up is +y), drag (how fast velocity eases to the wind) and wind; with `dragGravity` off, drag slows only the launch and gravity pulls at full strength.",
    },
    FlowDef {
        kind: "turbulence",
        title: "Turbulence",
        group: Group::Motion,
        flow: Flow::Through,
        expand: Some(motion::turbulence),
        settings: &[
            number("strength", 4.0),
            number("scale", 2.0),
            number("speed", 1.0),
            choice("mode", "push", &["push", "offset"]),
        ],
        help: "A swirling noise field, whirls `scale` metres across, changing at `speed`: it pushes particles about (`strength` metres a second²), or with `mode` offset sets them `strength` metres off their path at most, the sway growing in over the first quarter of their life.",
    },
    FlowDef {
        kind: "orbit",
        title: "Orbit",
        group: Group::Motion,
        flow: Flow::Through,
        expand: Some(motion::orbit),
        settings: &[
            range("speed", &[90.0, 90.0]),
            vector("axis", &[0.0, 1.0, 0.0]),
            number("pull", 0.0),
        ],
        help: "Swirls particles around the emitter's `axis`, degrees a second (negative turns the other way); `pull` draws them in towards the axis over their life, that share of their distance from it gone by the end (negative pushes them out).",
    },
    FlowDef {
        kind: "path",
        title: "Path",
        group: Group::Motion,
        flow: Flow::Through,
        expand: Some(motion::path),
        settings: &[
            choice("from", "emitter", &["emitter", "caster", "target"]),
            vector("fromOffset", &[0.0, 0.0, 0.0]),
            choice("to", "target", &["emitter", "caster", "target"]),
            vector("toOffset", &[0.0, 0.0, 0.0]),
            curve("progress", LINEAR),
            number("arc", 0.0),
        ],
        help: "Moves particles from one place to another over their life: from and to the emitter, the caster or the target (each with an offset), along a progress curve, `arc` metres high in the middle. A falling star, a homing mote.",
    },
    FlowDef {
        kind: "beam",
        title: "Beam",
        group: Group::Motion,
        flow: Flow::Through,
        expand: Some(motion::beam),
        settings: &[
            vector("fromOffset", &[0.0, 0.0, 0.0]),
            vector("toOffset", &[0.0, 0.0, 0.0]),
            number("amplitude", 0.0),
            number("waves", 1.0),
            number("speed", 1.0),
            number("jitter", 0.0),
            number("hops", 0.0),
            number("bends", 0.0),
            number("fork", 0.0),
        ],
        help: "Lays particles along the line from the caster to the target by their share of the batch, swaying sideways in `waves` waves of `amplitude` metres travelling at `speed`, flickering by `jitter` metres. With `hops`, the line is a bolt redrawn that many times a second: each point jumps up to `jitter` metres aside on `bends` metres of broad bends, both tapering to the ends, and a `fork` above 0 lays that fork of the bolt instead (a thinner branch leaving it at a random point, fading to its tip). Its ends are the units' feet: `fromOffset` and `toOffset` raise them to the units' bodies (a beam left at the feet lies flat on the ground).",
    },
    FlowDef {
        kind: "bounce",
        title: "Bounce",
        group: Group::Motion,
        flow: Flow::Through,
        expand: Some(motion::bounce),
        settings: &[
            number("restitution", 0.5),
            number("friction", 0.2),
            choice("onHit", "bounce", &["bounce", "die"]),
        ],
        help: "Particles meeting the ground bounce back up (`restitution` of their speed, `friction` lost along the ground) or die; an Emit after it can fire on each hit.",
    },
    FlowDef {
        kind: "sizeOverLife",
        title: "Size over life",
        group: Group::Appearance,
        flow: Flow::Through,
        expand: Some(appearance::size_over_life),
        settings: &[
            range("size", &[1.0, 1.0]),
            curve("curve", FLAT),
            number("stretch", 0.0),
        ],
        help: "Size in metres (full width) times a curve over life; `stretch` lengthens particles along their velocity (seconds of travel).",
    },
    FlowDef {
        kind: "colourOverLife",
        title: "Colour over life",
        group: Group::Appearance,
        flow: Flow::Through,
        expand: Some(appearance::colour_over_life),
        settings: &[
            gradient("gradient", WHITE_FADE),
            range("brightness", &[1.0, 1.0]),
            vector("shift", &[0.0, 0.0, 0.0]),
            number("hue", 0.0),
            choice("team", "off", &["off", "on"]),
            range("opacity", &[1.0, 1.0]),
        ],
        help: "Colour and alpha over life (values above 1 glow), times a brightness per particle, shifted in hue, saturation and value; `hue` turns each particle's hue by a random amount up to that share of the colour wheel; `team` on tints it by the owner's player colour; `opacity` scales its alpha alone.",
    },
    FlowDef {
        kind: "spin",
        title: "Spin",
        group: Group::Appearance,
        flow: Flow::Through,
        expand: Some(appearance::spin),
        settings: &[range("angle", &[0.0, 360.0]), range("speed", &[0.0, 0.0])],
        help: "Start angle and spin, degrees and degrees a second.",
    },
    FlowDef {
        kind: "flipbook",
        title: "Flipbook",
        group: Group::Appearance,
        flow: Flow::Through,
        expand: Some(appearance::flipbook),
        settings: &[
            number("columns", 8.0),
            number("rows", 8.0),
            number("first", 0.0),
            number("last", 63.0),
            choice("play", "life", &["life", "rate", "random"]),
            number("loops", 1.0),
            number("fps", 30.0),
            choice("start", "first", &["first", "random"]),
            choice("repeat", "loop", &["loop", "once", "pingpong"]),
            choice("blend", "off", &["off", "on"]),
        ],
        help: "Frames of an atlas: played over life (`loops` times), at `fps`, or one random frame; `repeat` loops them, holds the last or plays back and forth; `blend` cross-fades each frame into the next.",
    },
    FlowDef {
        kind: "shading",
        title: "Shading",
        group: Group::Appearance,
        flow: Flow::Through,
        expand: Some(appearance::shading),
        settings: &[
            Setting {
                name: "ramp",
                kind: Kind::Gradient,
                default: Default::Keys(WHITE),
                wired: false,
            },
            curve("heat", FLAT),
            curve("erosion", NONE),
            number("softness", 0.1),
            curve("additive", FLAT),
        ],
        help: "How the texture is shaded over life, each only when set: its brightness, times `heat`, picks its colour from `ramp` (a white core, an orange body, a red rim); `erosion` cuts texels whose alpha falls below it (`softness` wide), so sprites break up from their thin edges; `additive` says how much each adds light (1) or covers (0).",
    },
    FlowDef {
        kind: "emit",
        title: "Emit",
        group: Group::Events,
        flow: Flow::Through,
        expand: Some(events::emit),
        settings: &[
            choice(
                "when",
                "death",
                &[
                    "death", "birth", "interval", "distance", "step", "bounce", "end",
                ],
            ),
            number("interval", 0.1),
            range("count", &[1.0, 1.0]),
            number("chance", 1.0),
            Setting {
                name: "rateCurve",
                kind: Kind::Curve,
                default: Default::Keys(FLAT),
                wired: false,
            },
        ],
        help: "Fires an event other layers' Spawners listen to: when a particle dies or is born, every `interval` seconds or metres, every step, on a bounce, or once when the effect ends; `chance` per firing; `rateCurve` scales how often over the particle's life (a spray tapering off). Children start where it happened.",
    },
    FlowDef {
        kind: "billboard",
        title: "Billboard",
        group: Group::Draw,
        flow: Flow::Sink,
        expand: Some(draw::renderer),
        settings: &[
            text("texture", ""),
            choice("blend", "additive", &["additive", "alpha", "distort"]),
            choice(
                "facing",
                "camera",
                &["camera", "ground", "axis", "velocity", "column"],
            ),
            vector("axis", &[0.0, 1.0, 0.0]),
            number("soft", 0.0),
            number("core", 0.0),
            number("aspect", 1.0),
            number("taper", 1.0),
        ],
        help: "Textured sprites with the particles' size, colour, spin and frame: facing the camera, flat on the ground, along `axis` or along their velocity, or as an open column around `axis` (as tall as it is long, centred on the particle, both faces drawn, the texture wrapped around it), its foot as wide as the size and its top `taper` of that; `soft` metres fade where they meet the scene; `core` (0–1) burns their densest part white; `aspect` is their height as a share of their width.",
    },
    FlowDef {
        kind: "ribbon",
        title: "Ribbon",
        group: Group::Draw,
        flow: Flow::Sink,
        expand: Some(draw::renderer),
        settings: &[
            text("texture", ""),
            choice("blend", "additive", &["additive", "alpha"]),
            number("tiling", 1.0),
            number("tile", 0.0),
            number("scroll", 0.0),
        ],
        help: "A strip through the particles in birth order (each parent's children a strip of their own), as wide as their size. Its texture runs `tiling` times down it, or with `tile` repeats every `tile` metres from its head (the caster, on a beam); `scroll` slides it along that many repeats a second.",
    },
    FlowDef {
        kind: "light",
        title: "Light",
        group: Group::Draw,
        flow: Flow::Sink,
        expand: None,
        settings: &[number("strength", 1.0)],
        help: "A point light at each particle: Colour over life gives its colour (times its alpha and `strength`), Size over life its reach in metres. Lights follow the Spawner, Shape, Path and appearance nodes; ranges take their middle.",
    },
    FlowDef {
        kind: "mesh",
        title: "Mesh",
        group: Group::Draw,
        flow: Flow::Sink,
        expand: None,
        settings: &[
            text("model", ""),
            number("index", 1.0),
            vector("rotation", &[0.0, 0.0, 0.0]),
            text("clip", ""),
            number("speed", 1.0),
            choice("loop", "on", &["on", "off"]),
            choice("facing", "fixed", &["fixed", "travel"]),
        ],
        help: "A model at each particle (model `index` of the asset): scaled by Size over life, tinted by Colour over life (its alpha the model's opacity), turned by `rotation` (degrees) and Spin about its up axis, or along its travel; playing `clip` at `speed`.",
    },
    FlowDef {
        kind: "sound",
        title: "Sound",
        group: Group::Draw,
        flow: Flow::Sink,
        expand: None,
        settings: &[text("sound", "")],
        help: "Plays a sound event as each particle is born, where it is; a looping sound holds while the particle lives.",
    },
    // Values.
    FlowDef {
        kind: "randomRange",
        title: "Random range",
        group: Group::Values,
        flow: Flow::Value,
        expand: None,
        settings: &[vector("min", &[0.0]), vector("max", &[1.0])],
        help: "A random value per particle between `min` and `max` (per component).",
    },
    FlowDef {
        kind: "curveOverLife",
        title: "Curve over life",
        group: Group::Values,
        flow: Flow::Value,
        expand: None,
        settings: &[curve("curve", FADE_IN_OUT)],
        help: "A curve sampled by the particle's life.",
    },
    FlowDef {
        kind: "curveOverTime",
        title: "Curve over time",
        group: Group::Values,
        flow: Flow::Value,
        expand: None,
        settings: &[
            curve("curve", FADE_IN_OUT),
            number("period", 1.0),
            choice("clock", "particle", &["particle", "effect"]),
        ],
        help: "A curve over `period` seconds of the particle's age (or, with `clock` effect, of the effect's time, the same for every particle), repeating: a pulse, a flicker, a slow breath, a fade over the whole effect.",
    },
    FlowDef {
        kind: "gradientOverLife",
        title: "Gradient over life",
        group: Group::Values,
        flow: Flow::Value,
        expand: None,
        settings: &[gradient("gradient", WHITE_FADE)],
        help: "Colour and alpha over the particle's life.",
    },
    FlowDef {
        kind: "particleValue",
        title: "Particle value",
        group: Group::Values,
        flow: Flow::Value,
        expand: None,
        settings: &[choice(
            "value",
            "life",
            &["life", "age", "speed", "height", "position", "velocity"],
        )],
        help: "One of the particle's own values: its life share (0 at birth, 1 at death), age in seconds, speed, height, position or velocity.",
    },
];
