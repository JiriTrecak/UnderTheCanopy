//! Formats and the frame's render targets.

/// HDR scene colour.
pub const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Scene depth: reverse-Z (1 near, 0 far), compared with `Greater`.
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// The sun's map: standard depth (0 at the sun side).
pub const SHADOW_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// MSAA samples of the scene (D24, Q2).
pub const SAMPLES: u32 = 4;

static SAMPLE_COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(SAMPLES);

static SAMPLES_CHOSEN: std::sync::Once = std::sync::Once::new();

/// The scene's samples a pixel: [`SAMPLES`] (multisampled), or 1 under the Unreal model with
/// its finishing passes, whose anti-aliasing is FXAA after the tone curve (D182). One count per
/// process: every scene pipeline and target is made for it, on whichever thread builds them,
/// so the first renderer chooses it from its look ([`choose_samples`]) and it never changes.
/// A later look that asks for the other count is drawn at this one (FXAA over multisampling
/// still works, at the multisampling's cost).
pub fn samples() -> u32 {
    SAMPLE_COUNT.load(std::sync::atomic::Ordering::Relaxed)
}

/// Chooses the scene's sample count, the first time only ([`samples`]).
pub fn choose_samples(count: u32) {
    SAMPLES_CHOSEN.call_once(|| SAMPLE_COUNT.store(count, std::sync::atomic::Ordering::Relaxed));
}
/// Linear view depth of opaque surfaces, written by every opaque forward pipeline as its
/// second colour target and resolved with the colour: `rg` = the depth rounded to half
/// precision and the remainder, so interior pixels keep full precision through the
/// (averaging) resolve. Read by water-free post passes (contact shadows, haze).
pub const LINEAR_DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;
/// Images the renderer makes for the HUD (minimap, portrait): sRGB with premultiplied
/// alpha, for `canopy-ui` image nodes (`ImageDesc { srgb_view: true, premultiplied: true }`).
pub const UI_IMAGE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// Linear depth of the background (no surface), metres.
pub const FAR_DEPTH: f64 = 60000.0;

/// The forward pass's colour targets for a pipeline: HDR colour with `blend`, and the
/// linear depth, written only by opaque surfaces (`depth`). Every pipeline drawn in the
/// forward pass uses this list.
pub fn forward_targets(
    blend: Option<wgpu::BlendState>,
    depth: bool,
) -> [Option<wgpu::ColorTargetState>; 2] {
    [
        Some(wgpu::ColorTargetState {
            format: HDR_FORMAT,
            blend,
            write_mask: wgpu::ColorWrites::ALL,
        }),
        Some(wgpu::ColorTargetState {
            format: LINEAR_DEPTH_FORMAT,
            blend: None,
            write_mask: if depth {
                wgpu::ColorWrites::ALL
            } else {
                wgpu::ColorWrites::empty()
            },
        }),
    ]
}

/// The forward pass's targets for a depth-only draw (a prepass): nothing written.
pub fn depth_only_targets() -> [Option<wgpu::ColorTargetState>; 2] {
    [HDR_FORMAT, LINEAR_DEPTH_FORMAT].map(|format| {
        Some(wgpu::ColorTargetState {
            format,
            blend: None,
            write_mask: wgpu::ColorWrites::empty(),
        })
    })
}

/// Depth state of geometry shaded after its own depth prepass: only the samples the
/// prepass left it pass, and depth is already written.
pub fn scene_depth_equal() -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: DEPTH_FORMAT,
        depth_write_enabled: Some(false),
        depth_compare: Some(wgpu::CompareFunction::Equal),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    }
}

/// Depth state of geometry the occlusion prepass may already have drawn into the scene's
/// depth (the ground and opaque placed models, [`crate::occlusion`]): its own depth passes.
/// Its vertex position is invariant, so both passes place it exactly alike.
pub fn scene_depth_prepassed(write: bool) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
        ..scene_depth(write)
    }
}

/// Depth state of scene geometry.
pub fn scene_depth(write: bool) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: DEPTH_FORMAT,
        depth_write_enabled: Some(write),
        depth_compare: Some(wgpu::CompareFunction::Greater),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    }
}

/// Depth state of shadow casters, with a slope-scaled bias against acne.
pub fn shadow_depth() -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: SHADOW_FORMAT,
        depth_write_enabled: Some(true),
        depth_compare: Some(wgpu::CompareFunction::LessEqual),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState {
            constant: 2,
            slope_scale: 2.0,
            clamp: 0.0,
        },
    }
}

pub fn scene_multisample(alpha_to_coverage: bool) -> wgpu::MultisampleState {
    wgpu::MultisampleState {
        count: samples(),
        mask: !0,
        // (one sample a pixel has no coverage to share: cut-outs discard instead)
        alpha_to_coverage_enabled: alpha_to_coverage && samples() > 1,
    }
}

/// The scene's colour and depth at the internal resolution (output × render scale).
pub struct Targets {
    pub size: [u32; 2],
    pub color: wgpu::TextureView,
    pub resolved: wgpu::TextureView,
    /// The resolved colour's texture (copied for distortion) and its copy.
    pub resolved_texture: wgpu::Texture,
    pub scene_copy_texture: wgpu::Texture,
    pub scene_copy: wgpu::TextureView,
    pub depth: wgpu::TextureView,
    /// Multisampled linear depth (transient) and its resolve.
    pub linear: wgpu::TextureView,
    pub linear_resolved: wgpu::TextureView,
    pub linear_resolved_texture: wgpu::Texture,
    /// The linear depth as the opaque scene left it, for water that reads what lies behind
    /// it (Unreal's Single Layer Water, `water.wgsl fs_unreal`), with `scene_copy`.
    pub linear_copy_texture: wgpu::Texture,
    pub linear_copy: wgpu::TextureView,
    bytes: u64,
}

impl Targets {
    pub fn new(device: &wgpu::Device, size: [u32; 2]) -> Self {
        let extent = wgpu::Extent3d {
            width: size[0].max(1),
            height: size[1].max(1),
            depth_or_array_layers: 1,
        };
        let texture = |label, format, samples, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: extent,
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let make = |label, format, samples, usage| {
            texture(label, format, samples, usage)
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let attachment = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let resolved_texture = texture(
            "scene resolved",
            HDR_FORMAT,
            1,
            attachment | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
        );
        let scene_copy_texture = texture(
            "scene copy",
            HDR_FORMAT,
            1,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        // Multisampled colour and depth live only inside the forward pass: transient
        // attachments stay in tile memory on Apple GPUs (memoryless).
        let transient = attachment | wgpu::TextureUsages::TRANSIENT_ATTACHMENT;
        let pixels = u64::from(extent.width) * u64::from(extent.height);
        // With one sample a pixel the scene draws straight into the resolved colour and depth.
        let single = samples() == 1;
        let linear_resolved_texture = texture(
            "linear depth resolved",
            LINEAR_DEPTH_FORMAT,
            1,
            attachment | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
        );
        let linear_resolved =
            linear_resolved_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let linear_copy_texture = texture(
            "linear depth copy",
            LINEAR_DEPTH_FORMAT,
            1,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        let linear_copy = linear_copy_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let resolved = resolved_texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            size,
            color: if single {
                resolved.clone()
            } else {
                make("scene colour", HDR_FORMAT, SAMPLES, transient)
            },
            resolved,
            scene_copy: scene_copy_texture.create_view(&wgpu::TextureViewDescriptor::default()),
            resolved_texture,
            scene_copy_texture,
            // One sample a pixel: in memory, as the occlusion prepass draws it before the
            // forward pass keeps it (renderer.rs, Unreal's prepass).
            depth: if single {
                make("scene depth", DEPTH_FORMAT, 1, attachment)
            } else {
                make("scene depth", DEPTH_FORMAT, SAMPLES, transient)
            },
            linear: if single {
                linear_resolved.clone()
            } else {
                make("linear depth", LINEAR_DEPTH_FORMAT, SAMPLES, transient)
            },
            linear_resolved,
            linear_resolved_texture,
            linear_copy_texture,
            linear_copy,
            // Transient attachments take no memory where they are memoryless.
            bytes: pixels * if single { 28 } else { 24 },
        }
    }

    /// Memory of the targets that must exist in memory (the resolved colour and depth).
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}
