//! Effect graphs (D113, docs/effect-graph.md): an effect layer is a graph of nodes
//! connected by wires, compiled to GPU particle kernels.
//!
//! - [`graph`]: the file form of a graph, as effects store it and the node editor edits it.
//! - [`flow`]: the authoring nodes content is written in (D115): a chain from a Spawner to
//!   its renderers, with value nodes feeding settings; expanded into primitives.
//! - [`catalogue`]: every primitive node kind, its pins and the WGSL it compiles to.
//! - [`check`]: types, order and stages (constant, at birth, every step), inferred from
//!   what each node depends on.
//! - [`compile`]: a checked layer to its WGSL birth and update kernels.
//! - [`simplify`]: the same layer with its bookkeeping folded away (imported layers).
//! - [`track`]: layers ending in a Light, a Mesh or a Sound, which the CPU plays.

pub mod catalogue;
pub mod check;
pub mod compile;
pub mod flow;
pub mod graph;
pub mod simplify;
pub mod track;

pub use check::{Problem, Program, check};
pub use graph::{Graph, Node, Value, Wire};
