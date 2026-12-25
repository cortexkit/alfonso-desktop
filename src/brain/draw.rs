//! Drawing the brain on the app's graphics device. The brain is painted into its
//! own multisampled picture the size of its rectangle, and that picture is then
//! laid into Rune's pass at the brain's effect slot, cut by the slot's clip and
//! corners.

use std::collections::HashMap;
use std::num::NonZeroU64;

use rune::compose::DeviceKey;
use rune::render::EffectSite;
use rune::wgpu;
use rune::wgpu::util::DeviceExt;

use super::BrainView;
use super::mesh::{Glass, Model, Shape, Stroke, Tint, f64s, model};
use super::pick::{Camera, columns, depth};

/// The picture's format. Not sRGB: it holds encoded values and blends them as plain
/// numbers, which is part of the brain's look.
const PICTURE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// The bytes of the shaders' per-frame values: three matrices and a vector.
const FRAME_BYTES: u64 = 208;
/// The bytes of one shape's values: six vectors.
const LOOK_BYTES: u64 = 96;
/// The bytes of one placing of the picture: five vectors of floats and one
/// of words.
const PLACE_BYTES: u64 = 96;
/// How many times one frame can lay the picture: once, and a few more for a
/// slot playing its exit beside its replacement.
const PLACES: u32 = 8;
/// How lit a part's glow is at full light.
const GLOW_STRENGTH: f32 = 0.1;
/// The floor shadow's opacity.
const FLOOR_OPACITY: f32 = 0.14;

/// The brain's GLSL shaders. Colours arrive in linear light and are written as they
/// are; the glows and the floor shadow encode theirs, as three.js's built-in
/// materials do.
const BRAIN_WGSL: &str = r"
struct Frame {
    view_brain: mat4x4<f32>,
    view: mat4x4<f32>,
    projection: mat4x4<f32>,
    // The picture's width and height in pixels, the depth of the brain's
    // middle, and pixels per point.
    screen: vec4<f32>,
};

struct Look {
    // Colour and alpha where the glass faces the viewer (dots and lines use
    // only this one).
    base: vec4<f32>,
    // Colour and alpha at the glass's edges.
    edge: vec4<f32>,
    // The folds' colour and how much denser the glass is in them.
    groove: vec4<f32>,
    // The part's light: its colour and strength.
    lit: vec4<f32>,
    // How deep the far side fades over, opacity, and a dot's size.
    extra: vec4<f32>,
    // A glow's place in the brain and its size.
    place: vec4<f32>,
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<uniform> look: Look;

fn corner_of(i: u32) -> vec2<f32> {
    let right = i == 1u || i == 2u || i == 4u;
    let top = i == 2u || i == 4u || i == 5u;
    return vec2<f32>(select(-0.5, 0.5, right), select(-0.5, 0.5, top));
}

fn encoded(c: vec3<f32>) -> vec3<f32> {
    let low = c * 12.92;
    let high = 1.055 * pow(max(c, vec3<f32>(0.0031308)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(high, low, c <= vec3<f32>(0.0031308));
}

fn eased(low: f32, high: f32, x: f32) -> f32 {
    let t = clamp((x - low) / (high - low), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

struct GlassOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) to_eye: vec3<f32>,
    @location(2) groove: f32,
    @location(3) depth: f32,
};

@vertex
fn glass_vs(
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) groove: f32,
) -> GlassOut {
    let seen = frame.view_brain * vec4<f32>(position, 1.0);
    var out: GlassOut;
    out.normal = normalize((frame.view_brain * vec4<f32>(normal, 0.0)).xyz);
    out.to_eye = -seen.xyz;
    out.groove = groove;
    out.depth = seen.z;
    out.clip = frame.projection * seen;
    return out;
}

// Glass: nearly clear where the surface faces the viewer, denser at its
// edges and in its folds, fainter on the far side. Lit, it takes the colour.
@fragment
fn glass_fs(in: GlassOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let v = normalize(in.to_eye);
    let rim = 1.0 - abs(dot(n, v));
    let f = rim * rim;
    let far = clamp((frame.screen.z - in.depth) / look.extra.x, 0.0, 1.0);
    var colour = mix(look.base.rgb, look.edge.rgb, f);
    colour = mix(colour, look.groove.rgb, in.groove * 0.75);
    var a = mix(look.base.a, look.edge.a, f) + in.groove * look.groove.a;
    colour = mix(colour, look.lit.rgb, look.lit.a);
    a = mix(a, 0.3 + 0.48 * f + in.groove * 0.08, look.lit.a);
    a *= mix(1.0, mix(0.3, 0.2, look.lit.a), far);
    return vec4<f32>(colour, clamp(a * look.extra.y, 0.0, 1.0));
}

struct StrokeOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) far: f32,
    @location(1) corner: vec2<f32>,
};

fn stroke(far: f32, cover: f32) -> vec4<f32> {
    let colour = mix(look.base.rgb, look.lit.rgb, look.lit.a);
    let a = mix(look.base.a, min(1.0, look.base.a * 1.8 + 0.3), look.lit.a)
        * mix(1.0, 0.3, far * (1.0 - 0.6 * look.lit.a));
    return vec4<f32>(colour, a * cover * look.extra.y);
}

@vertex
fn line_vs(@location(0) position: vec3<f32>) -> StrokeOut {
    let seen = frame.view_brain * vec4<f32>(position, 1.0);
    var out: StrokeOut;
    out.far = clamp((frame.screen.z - seen.z) / 1.1, 0.0, 1.0);
    out.corner = vec2<f32>(0.0);
    out.clip = frame.projection * seen;
    return out;
}

@fragment
fn line_fs(in: StrokeOut) -> @location(0) vec4<f32> {
    return stroke(in.far, 1.0);
}

// A dot is a square facing the viewer, its size shrinking with distance as
// the design's point size did, cut round with a soft edge.
@vertex
fn dot_vs(@builtin(vertex_index) i: u32, @location(0) position: vec3<f32>) -> StrokeOut {
    let seen = frame.view_brain * vec4<f32>(position, 1.0);
    let size = look.extra.z * (6.0 / -seen.z);
    let corner = corner_of(i);
    var clip = frame.projection * seen;
    clip = vec4<f32>(clip.xy + corner * size * 2.0 / frame.screen.xy * clip.w, clip.zw);
    var out: StrokeOut;
    out.far = clamp((frame.screen.z - seen.z) / 1.1, 0.0, 1.0);
    out.corner = corner;
    out.clip = clip;
    return out;
}

@fragment
fn dot_fs(in: StrokeOut) -> @location(0) vec4<f32> {
    let d = length(in.corner);
    if (d > 0.5) {
        discard;
    }
    return stroke(in.far, eased(0.5, 0.15, d));
}

struct FlatOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

// A lit part's soft glow: a square facing the viewer at the part's anchor.
@vertex
fn glow_vs(@builtin(vertex_index) i: u32) -> FlatOut {
    let corner = corner_of(i);
    var seen = frame.view_brain * vec4<f32>(look.place.xyz, 1.0);
    seen = vec4<f32>(seen.xy + corner * look.place.w, seen.zw);
    var out: FlatOut;
    out.clip = frame.projection * seen;
    out.uv = corner;
    return out;
}

// The design's glow: white at the middle, 45% at four tenths of the way out,
// clear at the edge, tinted with the part's colour.
@fragment
fn glow_fs(in: FlatOut) -> @location(0) vec4<f32> {
    let r = length(in.uv) * 2.0;
    let a = select(
        mix(0.45, 0.0, clamp((r - 0.4) / 0.6, 0.0, 1.0)),
        mix(1.0, 0.45, r / 0.4),
        r < 0.4,
    );
    return vec4<f32>(encoded(look.lit.rgb), a * look.extra.y);
}

// The soft shadow the brain floats over: a flat oval below it that stays
// still while the brain turns.
@vertex
fn floor_vs(@builtin(vertex_index) i: u32) -> FlatOut {
    let corner = corner_of(i);
    let at = vec4<f32>(corner.x * 2.6, -1.5, corner.y * 1.0, 1.0);
    var out: FlatOut;
    out.clip = frame.projection * frame.view * at;
    out.uv = corner;
    return out;
}

// three.js read the design's shadow picture without decoding it and then
// encoded what it drew, so the shadow's colour is encoded twice.
@fragment
fn floor_fs(in: FlatOut) -> @location(0) vec4<f32> {
    let a = clamp(1.0 - length(in.uv) * 2.0, 0.0, 1.0);
    return vec4<f32>(encoded(encoded(look.base.rgb)), a * look.extra.y);
}
";

/// Lays the brain's picture into Rune's pass. Rune's clip functions are put
/// in front of it, so the picture is cut exactly as the elements around it.
const PLACE_WGSL: &str = r"
struct Place {
    // The slot in window pixels: x, y, width, height.
    rect: vec4<f32>,
    // The pass's top left in window pixels, and its size.
    target_area: vec4<f32>,
    // The slot's clip and its own corner radii, in window pixels.
    clip: vec4<f32>,
    radii: vec4<f32>,
    // Opacity, 1 when the pass blends encoded colours, and the pass's
    // scroll-fade stops.
    mode: vec4<f32>,
    // The slot's soft clip edges, packed as Rune packs them.
    fade: vec4<u32>,
};

@group(0) @binding(0) var<uniform> place: Place;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var picture_sampler: sampler;

struct PlaceOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) window: vec2<f32>,
};

@vertex
fn place_vs(@builtin(vertex_index) i: u32) -> PlaceOut {
    let right = i == 1u || i == 2u || i == 4u;
    let down = i == 2u || i == 4u || i == 5u;
    let uv = vec2<f32>(select(0.0, 1.0, right), select(0.0, 1.0, down));
    let window = place.rect.xy + uv * place.rect.zw;
    let local = window - place.target_area.xy;
    var out: PlaceOut;
    out.clip = vec4<f32>(local.x / place.target_area.z * 2.0 - 1.0, 1.0 - local.y / place.target_area.w * 2.0, 0.0, 1.0);
    out.uv = uv;
    out.window = window;
    return out;
}

fn linear_light(c: vec3<f32>) -> vec3<f32> {
    let low = c / 12.92;
    let high = pow((max(c, vec3<f32>(0.04045)) + 0.055) / 1.055, vec3<f32>(2.4));
    return select(high, low, c <= vec3<f32>(0.04045));
}

@fragment
fn place_fs(in: PlaceOut) -> @location(0) vec4<f32> {
    var colour = textureSample(picture, picture_sampler, in.uv);
    // The picture holds encoded colours; a pass that blends in linear light
    // takes them decoded.
    if (place.mode.y < 0.5 && colour.a > 0.0) {
        colour = vec4<f32>(linear_light(colour.rgb / colour.a) * colour.a, colour.a);
    }
    let half = place.rect.zw * 0.5;
    let own = clamp(0.5 - sd_rounded(in.window - place.rect.xy - half, half, place.radii), 0.0, 1.0);
    let cover = clip_alpha_stops(in.window, place.clip, place.fade, place.mode.zw) * own * place.mode.x;
    return colour * cover;
}
";

fn floats(values: impl IntoIterator<Item = f32>) -> Vec<u8> {
    values.into_iter().flat_map(f32::to_ne_bytes).collect()
}

fn channels(c: rune::Color) -> [f32; 3] {
    [c.r, c.g, c.b]
}

/// See-through blending of colours that are not premultiplied.
const SEE_THROUGH: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::SrcAlpha,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
};

const GLASS_ATTRIBUTES: [wgpu::VertexAttribute; 3] = [
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x3,
        offset: 0,
        shader_location: 0,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x3,
        offset: 12,
        shader_location: 1,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32,
        offset: 24,
        shader_location: 2,
    },
];

const POINT_ATTRIBUTES: [wgpu::VertexAttribute; 1] = [wgpu::VertexAttribute {
    format: wgpu::VertexFormat::Float32x3,
    offset: 0,
    shader_location: 0,
}];

/// One of the brain's pipelines: which shader entries, which vertices, which
/// primitives and which faces are culled.
struct Recipe<'a> {
    label: &'a str,
    vertex: &'a str,
    fragment: &'a str,
    buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    topology: wgpu::PrimitiveTopology,
    cull: Option<wgpu::Face>,
}

struct Pipelines {
    /// The glass's far faces, drawn first, and then its near faces, as
    /// three.js draws a two-sided see-through material.
    glass_back: wgpu::RenderPipeline,
    glass_front: wgpu::RenderPipeline,
    lines: wgpu::RenderPipeline,
    dots: wgpu::RenderPipeline,
    glow: wgpu::RenderPipeline,
    floor: wgpu::RenderPipeline,
}

/// What the brain draws, in order: its shapes, then each part's glow, then the
/// floor shadow.
#[derive(Clone, Copy, Debug)]
enum Item {
    Shape(usize),
    Glow(usize),
    Floor,
}

/// The picture of the brain, the size of its rectangle in pixels.
struct Picture {
    size: [u32; 2],
    /// Where the brain is drawn when the device smooths edges with several
    /// samples a pixel; resolved into `resolved`.
    multisampled: Option<wgpu::TextureView>,
    resolved: wgpu::TextureView,
    place: wgpu::BindGroup,
}

/// What the picture shows, so an unchanged frame doesn't paint it again.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    size: [u32; 2],
    scale: f32,
    view: BrainView,
}

/// Lays the picture into Rune's passes.
struct Placer {
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    shader: wgpu::ShaderModule,
    sampler: wgpu::Sampler,
    uniforms: wgpu::Buffer,
    stride: u64,
    /// One pipeline per pass format: the window's, or a layer's.
    pipelines: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
}

/// Everything the brain keeps on one device.
pub(super) struct Gpu {
    pub(super) key: DeviceKey,
    samples: u32,
    largest: u32,
    stride: u64,
    frame: wgpu::Buffer,
    looks: wgpu::Buffer,
    bind: wgpu::BindGroup,
    glass_vertices: wgpu::Buffer,
    glass_indices: wgpu::Buffer,
    lines: wgpu::Buffer,
    dots: wgpu::Buffer,
    pipelines: Pipelines,
    placer: Placer,
    picture: Option<Picture>,
    shown: Option<Shown>,
    /// How many times the picture has been painted.
    #[cfg(test)]
    pub(super) paints: usize,
}

fn uniform_entry(binding: u32, dynamic: bool, size: u64) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: dynamic,
            min_binding_size: NonZeroU64::new(size),
        },
        count: None,
    }
}

fn uniforms(device: &wgpu::Device, label: &str, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn contents(
    device: &wgpu::Device,
    label: &str,
    bytes: &[u8],
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytes,
        usage,
    })
}

/// `size` rounded up to the device's step between uniform slots.
fn slot_stride(device: &wgpu::Device, size: u64) -> u64 {
    let step = u64::from(device.limits().min_uniform_buffer_offset_alignment).max(1);
    size.div_ceil(step) * step
}

impl Pipelines {
    fn new(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, samples: u32) -> Pipelines {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("brain"),
            source: wgpu::ShaderSource::Wgsl(BRAIN_WGSL.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("brain"),
            bind_group_layouts: &[Some(layout)],
            immediate_size: 0,
        });
        let make = |recipe: Recipe<'_>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(recipe.label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(recipe.vertex),
                    compilation_options: Default::default(),
                    buffers: recipe.buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology: recipe.topology,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: recipe.cull,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState {
                    count: samples,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(recipe.fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: PICTURE,
                        blend: Some(SEE_THROUGH),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let glass = [Some(wgpu::VertexBufferLayout {
            array_stride: 28,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &GLASS_ATTRIBUTES,
        })];
        let lines = [Some(wgpu::VertexBufferLayout {
            array_stride: 12,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &POINT_ATTRIBUTES,
        })];
        let dots = [Some(wgpu::VertexBufferLayout {
            array_stride: 12,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &POINT_ATTRIBUTES,
        })];
        let triangles = wgpu::PrimitiveTopology::TriangleList;
        let glass_with = |label, cull| Recipe {
            label,
            vertex: "glass_vs",
            fragment: "glass_fs",
            buffers: &glass,
            topology: triangles,
            cull: Some(cull),
        };
        let flat = |label, vertex, fragment| Recipe {
            label,
            vertex,
            fragment,
            buffers: &[],
            topology: triangles,
            cull: None,
        };
        Pipelines {
            glass_back: make(glass_with("brain glass, far faces", wgpu::Face::Front)),
            glass_front: make(glass_with("brain glass, near faces", wgpu::Face::Back)),
            lines: make(Recipe {
                label: "brain lines",
                vertex: "line_vs",
                fragment: "line_fs",
                buffers: &lines,
                topology: wgpu::PrimitiveTopology::LineList,
                cull: None,
            }),
            dots: make(Recipe {
                label: "brain dots",
                vertex: "dot_vs",
                fragment: "dot_fs",
                buffers: &dots,
                topology: triangles,
                cull: None,
            }),
            glow: make(flat("brain glows", "glow_vs", "glow_fs")),
            floor: make(flat("brain floor shadow", "floor_vs", "floor_fs")),
        }
    }
}

impl Placer {
    fn new(device: &wgpu::Device) -> Placer {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("brain placing"),
            entries: &[
                uniform_entry(0, true, PLACE_BYTES),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("brain placing"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("brain placing"),
            source: wgpu::ShaderSource::Wgsl(
                format!("{}\n{PLACE_WGSL}", rune::render::CLIP_WGSL).into(),
            ),
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("brain picture"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let stride = slot_stride(device, PLACE_BYTES);
        Placer {
            uniforms: uniforms(device, "brain placing", stride * u64::from(PLACES)),
            layout,
            pipeline_layout,
            shader,
            sampler,
            stride,
            pipelines: HashMap::new(),
        }
    }

    fn pipeline(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> &wgpu::RenderPipeline {
        if !self.pipelines.contains_key(&format) {
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("brain placing"),
                layout: Some(&self.pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &self.shader,
                    entry_point: Some("place_vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &self.shader,
                    entry_point: Some("place_fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
            self.pipelines.insert(format, pipeline);
        }
        &self.pipelines[&format]
    }
}

impl Picture {
    fn new(device: &wgpu::Device, placer: &Placer, size: [u32; 2], samples: u32) -> Picture {
        let texture = |label: &str, samples: u32, usage: wgpu::TextureUsages| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format: PICTURE,
                    usage,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let resolved = texture(
            "brain picture",
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let multisampled = (samples > 1).then(|| {
            texture(
                "brain picture, multisampled",
                samples,
                wgpu::TextureUsages::RENDER_ATTACHMENT,
            )
        });
        let place = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("brain placing"),
            layout: &placer.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &placer.uniforms,
                        offset: 0,
                        size: NonZeroU64::new(PLACE_BYTES),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&resolved),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&placer.sampler),
                },
            ],
        });
        Picture {
            size,
            multisampled,
            resolved,
            place,
        }
    }
}

impl Gpu {
    /// Builds the brain's pipelines and uploads its shapes on `device`.
    /// With no adapter to ask, as for a renderer Rune doesn't host, it
    /// smooths edges with four samples, which every WebGPU device supports
    /// for this format.
    pub(super) fn new(
        device: &wgpu::Device,
        adapter: Option<&wgpu::Adapter>,
        key: DeviceKey,
    ) -> Gpu {
        let model = model();
        let samples = match adapter {
            Some(adapter)
                if !adapter
                    .get_texture_format_features(PICTURE)
                    .flags
                    .sample_count_supported(4) =>
            {
                1
            }
            _ => 4,
        };
        let stride = slot_stride(device, LOOK_BYTES);
        let items = (model.draws.len() + model.parts.len() + 1) as u64;
        let frame = uniforms(device, "brain frame", FRAME_BYTES);
        let looks = uniforms(device, "brain looks", stride * items);
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("brain"),
            entries: &[
                uniform_entry(0, false, FRAME_BYTES),
                uniform_entry(1, true, LOOK_BYTES),
            ],
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("brain"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: frame.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &looks,
                        offset: 0,
                        size: NonZeroU64::new(LOOK_BYTES),
                    }),
                },
            ],
        });
        let glass = &model.glass;
        let vertices = floats(
            glass
                .positions
                .iter()
                .zip(&glass.normals)
                .zip(&glass.groove)
                .flat_map(|((p, n), g)| [p[0], p[1], p[2], n[0], n[1], n[2], *g]),
        );
        let indices: Vec<u8> = glass.indices.iter().flat_map(|i| i.to_ne_bytes()).collect();
        let vertex = wgpu::BufferUsages::VERTEX;
        Gpu {
            key,
            samples,
            largest: device.limits().max_texture_dimension_2d,
            stride,
            glass_vertices: contents(device, "brain glass", &vertices, vertex),
            glass_indices: contents(device, "brain glass", &indices, wgpu::BufferUsages::INDEX),
            lines: contents(
                device,
                "brain lines",
                &floats(model.lines.iter().flatten().copied()),
                vertex,
            ),
            dots: contents(
                device,
                "brain dots",
                &floats(model.dots.iter().flatten().copied()),
                vertex,
            ),
            pipelines: Pipelines::new(device, &layout, samples),
            placer: Placer::new(device),
            frame,
            looks,
            bind,
            picture: None,
            shown: None,
            #[cfg(test)]
            paints: 0,
        }
    }

    #[cfg(test)]
    pub(super) fn picture_size(&self) -> Option<[u32; 2]> {
        self.picture.as_ref().map(|p| p.size)
    }

    /// Paints the brain for a slot at `rect` (window pixels: x, y, width,
    /// height) with `scale` pixels a point, unless the picture already shows
    /// exactly this. Returns whether it painted.
    pub(super) fn paint(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        (rect, scale): ([f32; 4], f32),
        view: &BrainView,
    ) -> bool {
        let side = |pixels: f32| (pixels.round().max(1.) as u32).min(self.largest);
        let shown = Shown {
            size: [side(rect[2]), side(rect[3])],
            scale,
            view: view.clone(),
        };
        if self.picture.is_some() && self.shown.as_ref() == Some(&shown) {
            return false;
        }
        let size = shown.size;
        if self.picture.as_ref().is_none_or(|p| p.size != size) {
            self.picture = Some(Picture::new(device, &self.placer, size, self.samples));
        }
        let scale = scale.max(f32::EPSILON);
        let camera = Camera::new([rect[2] / scale, rect[3] / scale], view.angle);
        let model = model();
        let items = order(model, &camera, view);

        let mut frame = Vec::with_capacity(FRAME_BYTES as usize);
        for m in [&camera.view_brain, &camera.view, &camera.projection] {
            frame.extend(floats(columns(m)));
        }
        frame.extend(floats([
            size[0] as f32,
            size[1] as f32,
            camera.middle_depth as f32,
            scale,
        ]));
        queue.write_buffer(&self.frame, 0, &frame);
        let mut looks = vec![0u8; self.stride as usize * items.len()];
        for (slot, item) in items.iter().enumerate() {
            let at = slot * self.stride as usize;
            looks[at..at + LOOK_BYTES as usize]
                .copy_from_slice(&floats(look(model, view, *item, scale)));
        }
        queue.write_buffer(&self.looks, 0, &looks);

        let Some(picture) = &self.picture else {
            return false;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("brain"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: picture.multisampled.as_ref().unwrap_or(&picture.resolved),
                depth_slice: None,
                resolve_target: picture.multisampled.as_ref().map(|_| &picture.resolved),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: if picture.multisampled.is_some() {
                        wgpu::StoreOp::Discard
                    } else {
                        wgpu::StoreOp::Store
                    },
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_index_buffer(self.glass_indices.slice(..), wgpu::IndexFormat::Uint32);
        let p = &self.pipelines;
        for (slot, item) in items.iter().enumerate() {
            pass.set_bind_group(0, &self.bind, &[(slot as u64 * self.stride) as u32]);
            match *item {
                Item::Shape(i) => match model.draws[i].shape {
                    Shape::Glass { first, count, .. } => {
                        pass.set_vertex_buffer(0, self.glass_vertices.slice(..));
                        for pipeline in [&p.glass_back, &p.glass_front] {
                            pass.set_pipeline(pipeline);
                            pass.draw_indexed(first..first + count, 0, 0..1);
                        }
                    }
                    Shape::Lines { first, count, .. } if count > 0 => {
                        pass.set_pipeline(&p.lines);
                        pass.set_vertex_buffer(0, self.lines.slice(..));
                        pass.draw(first..first + count, 0..1);
                    }
                    Shape::Dots { first, count, .. } if count > 0 => {
                        pass.set_pipeline(&p.dots);
                        pass.set_vertex_buffer(0, self.dots.slice(..));
                        pass.draw(0..6, first..first + count);
                    }
                    Shape::Lines { .. } | Shape::Dots { .. } => {}
                },
                Item::Glow(_) => {
                    pass.set_pipeline(&p.glow);
                    pass.draw(0..6, 0..1);
                }
                Item::Floor => {
                    pass.set_pipeline(&p.floor);
                    pass.draw(0..6, 0..1);
                }
            }
        }
        drop(pass);
        self.shown = Some(shown);
        #[cfg(test)]
        {
            self.paints += 1;
        }
        true
    }

    /// Lays the picture into Rune's pass at the brain's slot. `call` counts
    /// the slots laid this frame, each with its own placing values.
    pub(super) fn place(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pass: &mut wgpu::RenderPass<'_>,
        site: &EffectSite<'_>,
        call: u32,
    ) {
        if call >= PLACES || site.size[0] == 0 || site.size[1] == 0 {
            return;
        }
        let Some(picture) = &self.picture else {
            return;
        };
        let instance = site.instance;
        let mut values = floats(
            [
                instance.rect,
                [
                    site.origin[0],
                    site.origin[1],
                    site.size[0] as f32,
                    site.size[1] as f32,
                ],
                instance.clip,
                instance.radii,
                [
                    site.opacity,
                    if site.srgb_blend { 1. } else { 0. },
                    site.fade_stops[0],
                    site.fade_stops[1],
                ],
            ]
            .into_iter()
            .flatten(),
        );
        values.extend(instance.fade.iter().flat_map(|w| w.to_ne_bytes()));
        let offset = u64::from(call) * self.placer.stride;
        queue.write_buffer(&self.placer.uniforms, offset, &values);
        let pipeline = self.placer.pipeline(device, site.format);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &picture.place, &[offset as u32]);
        pass.draw(0..6, 0..1);
    }
}

/// The values one item's shaders read, as six vectors.
fn look(model: &Model, view: &BrainView, item: Item, scale: f32) -> [f32; 24] {
    let tints = &view.tints;
    let mut out = [0.; 24];
    let mut put = |at: usize, values: &[f32]| out[at..at + values.len()].copy_from_slice(values);
    let lit = |part: &str| {
        view.light(part)
            .map_or(([0.; 3], 0.), |light| (light.colour, light.strength))
    };
    match item {
        Item::Shape(i) => {
            let draw = &model.draws[i];
            let (colour, strength) = lit(draw.part);
            put(12, &colour);
            put(15, &[strength]);
            match draw.shape {
                Shape::Glass {
                    glass: Glass { deep, alpha },
                    ..
                } => {
                    let (base, edge, range, folds, far) = if deep {
                        (tints.deep_glass, tints.deep_edge, [0.05, 0.3], 0., 0.45)
                    } else {
                        (tints.glass, tints.glass_edge, [0.02, 0.3], 0.08, 1.1)
                    };
                    let [a0, a1] = alpha.unwrap_or(range);
                    put(0, &channels(base));
                    put(3, &[a0]);
                    put(4, &channels(edge));
                    put(7, &[a1]);
                    put(8, &channels(tints.fold));
                    put(11, &[folds]);
                    put(16, &[far, 1.]);
                }
                Shape::Lines { stroke, .. } | Shape::Dots { stroke, .. } => {
                    let Stroke { tint, alpha, size } = stroke;
                    let colour = match tint {
                        Tint::Dot => tints.dot,
                        Tint::Strand => tints.strand,
                    };
                    put(0, &channels(colour));
                    put(3, &[alpha]);
                    put(16, &[0., 1., size * scale]);
                }
            }
        }
        Item::Glow(i) => {
            let part = &model.parts[i];
            let (colour, strength) = lit(part.id);
            put(12, &colour);
            put(15, &[strength]);
            put(17, &[strength * GLOW_STRENGTH]);
            put(20, &part.anchor);
            put(23, &[part.glow]);
        }
        Item::Floor => {
            put(0, &channels(tints.floor_shadow));
            put(17, &[FLOOR_OPACITY]);
        }
    }
    out
}

/// The drawing order for see-through shapes: by render order (a lit part's shapes
/// 10 later, so nothing in front of it muddies its colour), then the farthest
/// first, then the order they were made in. Glows of unlit parts are left out, as
/// they would add nothing.
fn order(model: &Model, camera: &Camera, view: &BrainView) -> Vec<Item> {
    let mut items: Vec<(u32, f64, usize, Item)> = Vec::new();
    for (i, draw) in model.draws.iter().enumerate() {
        let lit = view.light(draw.part).map_or(0., |light| light.strength);
        let order = draw.order + if lit > 0.25 { 10 } else { 0 };
        let distance = depth(&camera.view_brain, f64s(draw.centre));
        items.push((order, distance, i, Item::Shape(i)));
    }
    let made = model.draws.len();
    for (i, part) in model.parts.iter().enumerate() {
        let lit = view.light(part.id).map_or(0., |light| light.strength);
        if part.glow > 0. && lit > 0. {
            let distance = depth(&camera.view_brain, f64s(part.anchor));
            items.push((0, distance, made + i, Item::Glow(i)));
        }
    }
    let floor = depth(&camera.view, [0., -1.5, 0.]);
    items.push((0, floor, made + model.parts.len(), Item::Floor));
    items.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
    items.into_iter().map(|(.., item)| item).collect()
}
