//! Formats and the frame's render targets.

/// HDR scene colour.
pub const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Scene depth: reverse-Z (1 near, 0 far), compared with `Greater`.
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// The sun's map: standard depth (0 at the sun side).
pub const SHADOW_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Linear view depth of opaque surfaces, written by every opaque forward pipeline as its
/// second colour target: `rg` = the depth rounded to half precision and the remainder. Read
/// by the water, the effects' soft edges and the post passes.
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

/// The scene's colour and depth at the internal resolution (output × render scale), one
/// sample a pixel: the anti-aliasing is FXAA after the tone curve (D182).
pub struct Targets {
    pub size: [u32; 2],
    /// HDR colour, and its texture (copied for the water and for distortion).
    pub color: wgpu::TextureView,
    pub color_texture: wgpu::Texture,
    /// The colour as the opaque scene left it (the water's refraction, distortion).
    pub scene_copy_texture: wgpu::Texture,
    pub scene_copy: wgpu::TextureView,
    /// Depth, drawn first by the occlusion prepass when it runs (Unreal's prepass) and kept
    /// by the forward pass.
    pub depth: wgpu::TextureView,
    /// The linear depth of opaque surfaces ([`LINEAR_DEPTH_FORMAT`]) and its texture.
    pub linear: wgpu::TextureView,
    pub linear_texture: wgpu::Texture,
    /// The linear depth as the opaque scene left it, for water that reads what lies behind
    /// it (Unreal's Single Layer Water, `water.wgsl`), with `scene_copy`.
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
        let texture = |label, format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let view =
            |texture: &wgpu::Texture| texture.create_view(&wgpu::TextureViewDescriptor::default());
        let attachment = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let drawn =
            attachment | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC;
        let copied = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
        let color_texture = texture("scene colour", HDR_FORMAT, drawn);
        let scene_copy_texture = texture("scene copy", HDR_FORMAT, copied);
        let linear_texture = texture("linear depth", LINEAR_DEPTH_FORMAT, drawn);
        let linear_copy_texture = texture("linear depth copy", LINEAR_DEPTH_FORMAT, copied);
        let depth = view(&texture("scene depth", DEPTH_FORMAT, attachment));
        let pixels = u64::from(extent.width) * u64::from(extent.height);
        Self {
            size,
            color: view(&color_texture),
            color_texture,
            scene_copy: view(&scene_copy_texture),
            scene_copy_texture,
            depth,
            linear: view(&linear_texture),
            linear_texture,
            linear_copy: view(&linear_copy_texture),
            linear_copy_texture,
            // colour and its copy (8 + 8), depth (4), linear depth and its copy (4 + 4)
            bytes: pixels * 28,
        }
    }

    /// Memory of the targets.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}
