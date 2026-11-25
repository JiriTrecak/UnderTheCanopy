//! The ground's material as a picture from above (Unreal's runtime virtual texture of the
//! ground): its base colour and specular in one layer, its normal's two level components, its
//! roughness and where ground was drawn in the other. The block terrain draws it once, whole
//! (`terrain.wgsl fs_picture`), and the rock of placed models that takes the ground under it
//! reads it (`statics.wgsl ground_under`); a point's place in it is its world position modulo
//! the picture's span (`frame.wgsl ground_picture_at`).
//!
//! It is not the ground's lighting: the light bake (`bake.rs`) lights the ground.

/// The ground's material picture: one array of two layers, the colour (sRGB-encoded in the
/// shader, as one texture holds both kinds) then the normal.
pub struct GroundPicture {
    /// The picture, to read.
    pub view: wgpu::TextureView,
    /// The colour and the normal layer, to draw into.
    colour: wgpu::TextureView,
    normal: wgpu::TextureView,
    /// Texels per side (1: no picture).
    side: u32,
    /// Its texel on the ground, metres.
    texel: f32,
}

impl GroundPicture {
    /// Texels a metre of a block terrain's picture, and the most a side.
    const TEXELS_A_METRE: u32 = 4;
    const MOST: u32 = 2048;

    pub(crate) const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

    /// A block terrain's picture over its `span` metres, [`Self::TEXELS_A_METRE`] a metre (at
    /// most [`Self::MOST`] a side). None: the 1-texel stand-in.
    pub fn for_terrain(device: &wgpu::Device, span: Option<u32>) -> Self {
        match span {
            Some(span) => {
                let side = (span * Self::TEXELS_A_METRE).clamp(1, Self::MOST);
                Self::with_side(device, side, span as f32 / side as f32)
            }
            None => Self::with_side(device, 1, 1.0),
        }
    }

    /// The colour and the normal layer, to draw into.
    pub(crate) fn layers(&self) -> (&wgpu::TextureView, &wgpu::TextureView) {
        (&self.colour, &self.normal)
    }

    /// Texels a side (1: no picture) and its texel, metres.
    pub(crate) fn size(&self) -> (u32, f32) {
        (self.side, self.texel)
    }

    fn with_side(device: &wgpu::Device, side: u32, texel: f32) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ground picture"),
            size: wgpu::Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: 2,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: Self::FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let layer = |layer: u32| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            })
        };
        Self {
            view: texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            }),
            colour: layer(0),
            normal: layer(1),
            side,
            texel,
        }
    }
}
