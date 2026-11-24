//! `canopy-render`: the wgpu renderer (docs/renderer.md). It knows nothing about the
//! simulation: callers describe the world with plain data and drive a camera.

pub mod actors;
pub mod audit;
pub mod bake;
pub mod bench;
pub mod blockout;
pub mod camera;
pub mod capture;
pub mod cutaway;
pub mod details;
pub mod device;
pub mod dressing;
pub mod effects;
pub mod encode;
pub mod environment;
pub mod fog;
pub mod frame;
pub mod graph;
pub mod graph_fx;
pub mod graph_thumbs;
pub mod ground_picture;
pub mod half;
pub mod kept;
pub mod look;
pub mod material;
pub mod minimap;
pub mod motes;
pub mod occlusion;
pub mod portrait;
pub mod post;
pub mod priority;
pub mod quality;
pub mod renderer;
pub mod scenery_lights;
pub mod shader;
pub mod shadow;
pub mod statics;
pub mod targets;
pub mod terrain;
pub mod texture;
pub mod timing;
pub mod ui;
pub mod upload;
pub mod water;
pub mod world_data;
pub mod world_fog;
pub mod world_ui;

pub use camera::{CameraView, RtsCamera};
pub use device::{DeviceOptions, Gpu, GpuFeatures};
pub use portrait::{PortraitFraming, PortraitSubject};
pub use quality::{Preset, Quality};
pub use renderer::{
    EffectsLoader, Environment, FrameReport, Renderer, Triangles, World, WorldUpload, WorldUploader,
};
