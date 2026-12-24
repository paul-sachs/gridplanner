//! Renders the scene into an offscreen 4× MSAA colour + depth target before Rune's pass, then
//! blits it into the effect slot from inside `Renderer::draw_with`. In one pass: the sheet and its
//! drafting grid, the triangles, soft quads (contact shadows), highlights, then the line work,
//! which the bins' floors hide however far off they are (see `COVER`).
//! When something is highlighted, a pass before that finds the pixels where it shows, so its
//! outline is that of what shows, whatever its shape.

use std::collections::HashMap;

use glam::{Mat4, Vec2, Vec3, Vec4};
use rune::compose::{DeviceKey, Frame};
use rune::wgpu as g;

use crate::{Glow, Highlight, Line, SceneData, SceneStyle, Soft, Vertex};

const MSAA: u32 = 4;
/// Depths run from 1 near the eye to 0 far from it (see `Camera::view_proj`).
const DEPTH: g::TextureFormat = g::TextureFormat::Depth32Float;
const COLOR: g::TextureFormat = g::TextureFormat::Rgba8Unorm;

const UNIFORMS: &str = r#"
struct U {
    vp: mat4x4<f32>,
    inv_vp: mat4x4<f32>,
    eye: vec4<f32>,
    light: vec4<f32>,
    ghost_bg: vec4<f32>,
    view: vec4<f32>,
    sheet0: vec4<f32>,
    sheet1: vec4<f32>,
    sheet2: vec4<f32>,
    grid_minor: vec4<f32>,
    grid_major: vec4<f32>,
    ground0: vec4<f32>,
    ground1: vec4<f32>,
    ground2: vec4<f32>,
    selected0: vec4<f32>,
    selected1: vec4<f32>,
    hovered0: vec4<f32>,
    hovered1: vec4<f32>,
    invalid0: vec4<f32>,
    invalid1: vec4<f32>,
    edge0: vec4<f32>,
    edge1: vec4<f32>,
}
@group(0) @binding(0) var<uniform> u: U;
fn ghost_amount() -> f32 { return u.eye.w; }
fn ghosted(c: vec3<f32>) -> vec3<f32> { return mix(c, u.ghost_bg.rgb, ghost_amount() * (1.0 - u.ghost_bg.a)); }
// Lines are drawn this much nearer the eye than they are, so the faces they are on don't cut into
// them: more from farther, where a line's width on screen spans more of those faces.
fn line_bias(dist: f32) -> f32 { return 0.06 + 0.0009 * dist; }
"#;

const SCENE: &str = r#"
struct VOut { @builtin(position) p: vec4<f32>, @location(0) n: vec3<f32>, @location(1) c: vec4<f32> }
@vertex fn vs(@location(0) pos: vec3<f32>, @location(1) nrm: vec3<f32>, @location(2) col: vec4<f32>) -> VOut {
    if col.a < 0.0 {
        return VOut(vec4<f32>(2.0, 2.0, 2.0, 1.0), nrm, col);
    }
    return VOut(u.vp * vec4<f32>(pos, 1.0), nrm, col);
}
@fragment fn fs(i: VOut) -> @location(0) vec4<f32> {
    var c = i.c.rgb;
    // Alpha: 0 unlit, 1 lit; 2 and 3 the same but fading toward the sheet with the ghost amount;
    // 4 and 5 fading too, then dropping out halfway, as unlit ghosts (lines) always do.
    let ghost = i.c.a > 1.5;
    let drop = i.c.a > 3.5;
    let a = i.c.a - select(0.0, select(2.0, 4.0, drop), ghost);
    if ghost && (drop || a < 0.5) && ghost_amount() > 0.5 {
        discard;
    }
    if a > 0.5 {
        let n = normalize(i.n);
        let k = max(dot(n, u.light.xyz), 0.0);
        c = c * (u.light.w + (1.0 - u.light.w) * min(1.0, k * u.view.w));
    }
    if ghost {
        c = ghosted(c);
    }
    return vec4<f32>(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

const SHEET: &str = r#"
struct SOut { @builtin(position) p: vec4<f32> }
@vertex fn vs_sheet(@builtin(vertex_index) i: u32) -> SOut {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return SOut(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 1.0, 1.0));
}
// The drafting grid lies on the ground plane in world space, under the drawer: a ray from the
// eye through each pixel meets the plane, and the hit's distance to the nearest grid line, in
// pixels (from its screen-space derivative), gives an antialiased line about `w` pixels wide.
// A level fades out as its cells shrink toward a few pixels, so distant lines never alias, and
// the whole grid fades at grazing angles and away from the drawer.
fn grid_level(q: vec2<f32>, w: f32) -> f32 {
    let fw = max(fwidth(q), vec2<f32>(1e-6));
    let g = abs(fract(q - 0.5) - 0.5) / fw;
    let line = 1.0 - min(min(g.x, g.y) / w, 1.0);
    return line * (1.0 - smoothstep(0.12, 0.3, max(fw.x, fw.y)));
}
@fragment fn fs_sheet(i: SOut) -> @location(0) vec4<f32> {
    let size = u.view.xy;
    let uv = i.p.xy / size;
    let c = vec2<f32>(0.5, 0.45);
    let r = vec2<f32>(max(c.x, 1.0 - c.x), max(c.y, 1.0 - c.y)) * 1.41421356;
    let d = length((uv - c) / r);
    var col = select(mix(u.sheet1.rgb, u.sheet2.rgb, clamp((d - 0.45) / 0.55, 0.0, 1.0)),
                     mix(u.sheet0.rgb, u.sheet1.rgb, d / 0.45), d < 0.45);
    let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    let a = u.inv_vp * vec4<f32>(ndc, 1.0, 1.0);
    let b = u.inv_vp * vec4<f32>(ndc, 0.0, 1.0);
    let p0 = a.xyz / a.w;
    let ray = b.xyz / b.w - p0;
    let len = max(length(ray), 1e-6);
    let dy = select(ray.y, -1e-6, abs(ray.y) < 1e-6);
    let t = (u.ground1.x - p0.y) / dy;
    let hit = p0 + ray * t;
    // Drawer coordinates (the world's z runs the other way), from the baseplate grid's origin.
    let at = vec2<f32>(hit.x, -hit.z);
    let w = max(u.view.z * 0.7, 1.0);
    let major = grid_level((at - u.ground0.xy) / u.ground0.z, w);
    let minor = grid_level((at - u.ground2.xy) / u.ground0.w, w * 0.8);
    let grazing = smoothstep(0.015, 0.12, abs(ray.y) / len);
    let near = 1.0 - smoothstep(u.ground1.w, u.ground1.w * 2.6, length(at - u.ground1.yz));
    let k = select(0.0, grazing * near, t > 0.0);
    col = mix(col, u.grid_minor.rgb, u.grid_minor.a * minor * k);
    col = mix(col, u.grid_major.rgb, u.grid_major.a * major * k);
    return vec4<f32>(col, 1.0);
}
"#;

const SOFT: &str = r#"
struct FOut { @builtin(position) p: vec4<f32>, @location(0) uv: vec2<f32>, @location(1) feather: vec2<f32>, @location(2) c: vec4<f32>, @location(3) ghost: f32 }
@vertex fn vs_soft(@location(0) pos: vec3<f32>, @location(1) ghost: f32, @location(2) uv: vec2<f32>, @location(3) feather: vec2<f32>, @location(4) col: vec4<f32>) -> FOut {
    return FOut(u.vp * vec4<f32>(pos, 1.0), uv, feather, col, ghost);
}
@fragment fn fs_soft(i: FOut) -> @location(0) vec4<f32> {
    if i.ghost > 1.5 && ghost_amount() > 0.5 {
        discard;
    }
    let f = clamp((vec2<f32>(1.0) - abs(i.uv)) / max(i.feather, vec2<f32>(1e-4)), vec2<f32>(0.0), vec2<f32>(1.0));
    var a = i.c.a * smoothstep(0.0, 1.0, f.x) * smoothstep(0.0, 1.0, f.y);
    if i.ghost > 0.5 {
        a = a * (1.0 - ghost_amount());
    }
    return vec4<f32>(i.c.rgb, a);
}
"#;

/// Draws the depth of surfaces no line is on (`SceneData::covers`) as near as the lines are drawn,
/// so that a thin floor hides those under it from any distance.
const COVER: &str = r#"
// The thinnest a floor is.
const THIN: f32 = 1.2;
@vertex fn vs_cover(@location(0) pos: vec3<f32>, @location(2) col: vec4<f32>, @builtin(instance_index) room: u32) -> @builtin(position) vec4<f32> {
    if col.a > 3.5 && ghost_amount() > 0.5 {
        return vec4<f32>(2.0, 2.0, 2.0, 1.0);
    }
    let d = u.eye.xyz - pos;
    let l = max(length(d), 1e-3);
    let to = d / l;
    // A line is as near all across its width, so half of it (up to a point, to a corner) stands out
    // of a floor that slopes away from the eye. Where that is more than the floor is thick, raise
    // the floor by the rest, as far as there is room under the lines over it (tenths of a mm).
    let up = max(to.y, 0.05);
    let half = 2.0 * l * u.view.z / (u.view.y * length(vec3<f32>(u.vp[0].y, u.vp[1].y, u.vp[2].y)));
    let raise = clamp(half * sqrt(1.0 - min(up * up, 1.0)) - THIN, 0.0, f32(room) * 0.1);
    return u.vp * vec4<f32>(pos + to * (line_bias(l) + raise / up), 1.0);
}
@fragment fn fs_cover() -> @location(0) vec4<f32> { return vec4<f32>(0.0); }
"#;

const LINES: &str = r#"
struct LOut {
    @builtin(position) p: vec4<f32>,
    @location(0) c: vec4<f32>,
    @location(1) along: f32,
    @location(2) dash: vec2<f32>,
    @location(3) @interpolate(flat) flags: u32,
}
const SCREEN: u32 = 1u;
const SIL: u32 = 2u;
const GHOST: u32 = 4u;
const DROP: u32 = 8u;
fn off() -> LOut { return LOut(vec4<f32>(2.0, 2.0, 2.0, 1.0), vec4<f32>(0.0), 0.0, vec2<f32>(0.0), 0u); }
fn biased(p: vec3<f32>) -> vec3<f32> {
    let d = u.eye.xyz - p;
    let l = length(d);
    return p + d / max(l, 1e-3) * line_bias(l);
}
@vertex fn vs_line(
    @builtin(vertex_index) vi: u32,
    @location(0) a: vec3<f32>, @location(1) w: f32,
    @location(2) b: vec3<f32>, @location(3) flags: u32,
    @location(4) na: vec3<f32>, @location(5) dash_on: f32,
    @location(6) nb: vec3<f32>, @location(7) dash_off: f32,
    @location(8) col: vec4<f32>,
) -> LOut {
    var corners = array<vec2<f32>, 6>(vec2<f32>(0.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0));
    let corner = corners[vi];
    let size = u.view.xy;
    let s = u.view.z;
    var sa: vec2<f32>;
    var sb: vec2<f32>;
    var za = 1.0;
    var zb = 1.0;
    if (flags & SCREEN) != 0u {
        sa = vec2<f32>(a.x * s, size.y - a.y * s);
        sb = vec2<f32>(b.x * s, size.y - b.y * s);
    } else {
        if (flags & SIL) != 0u {
            let v = (a + b) * 0.5 - u.eye.xyz;
            if (dot(na, v) < 0.0) == (dot(nb, v) < 0.0) {
                return off();
            }
        }
        if (flags & DROP) != 0u && ghost_amount() > 0.5 {
            return off();
        }
        var pa = u.vp * vec4<f32>(biased(a), 1.0);
        var pb = u.vp * vec4<f32>(biased(b), 1.0);
        let eps = 1e-2;
        if pa.w < eps && pb.w < eps {
            return off();
        }
        if pa.w < eps {
            pa = mix(pa, pb, (eps - pa.w) / (pb.w - pa.w));
        }
        if pb.w < eps {
            pb = mix(pb, pa, (eps - pb.w) / (pa.w - pb.w));
        }
        sa = (pa.xy / pa.w * 0.5 + vec2<f32>(0.5)) * size;
        sb = (pb.xy / pb.w * 0.5 + vec2<f32>(0.5)) * size;
        za = pa.z / pa.w;
        zb = pb.z / pb.w;
    }
    let d0 = sb - sa;
    let len = length(d0);
    let d = select(vec2<f32>(1.0, 0.0), d0 / len, len > 1e-4);
    let perp = vec2<f32>(-d.y, d.x);
    let half = max(w * s * 0.5, 0.5);
    let t = corner.x;
    let p = mix(sa, sb, t) + perp * corner.y * half + d * (t * 2.0 - 1.0) * half;
    let ndc = p / size * 2.0 - vec2<f32>(1.0);
    var o: LOut;
    var z = mix(za, zb, t);
    if (flags & SCREEN) == 0u && all(a == b) {
        // A dot lies flat: wide as it is, it would stand out of a floor over it.
        let level = vec4<f32>(0.0, 1.0, 0.0, -biased(a).y) * u.inv_vp;
        z = -(level.x * ndc.x + level.y * ndc.y + level.w) / level.z;
    }
    o.p = vec4<f32>(ndc, clamp(z, 0.0, 1.0), 1.0);
    o.c = col;
    o.along = t * len + (t * 2.0 - 1.0) * half + half;
    o.dash = vec2<f32>(dash_on, dash_off) * s;
    o.flags = flags;
    return o;
}
@fragment fn fs_line(i: LOut) -> @location(0) vec4<f32> {
    if i.dash.x > 0.0 {
        let period = i.dash.x + i.dash.y;
        if i.along - floor(i.along / period) * period > i.dash.x {
            discard;
        }
    }
    var c = i.c.rgb;
    var a = i.c.a;
    if (i.flags & GHOST) != 0u {
        c = ghosted(c);
        a = a * (1.0 - 0.5 * ghost_amount());
    }
    return vec4<f32>(c, a);
}
"#;

/// Where highlighted things show: red the selected, green the one under the pointer, blue one that
/// can't be where it is, and alpha all of what is selected and shows through what hides it.
const MASK: &str = r#"
struct MOut { @builtin(position) p: vec4<f32>, @location(0) @interpolate(flat) glow: u32 }
struct DOut { @builtin(position) p: vec4<f32>, @location(0) a: f32 }
@vertex fn vs_depth(@location(0) pos: vec3<f32>, @location(1) nrm: vec3<f32>, @location(2) col: vec4<f32>) -> DOut {
    if col.a < 0.0 {
        return DOut(vec4<f32>(2.0, 2.0, 2.0, 1.0), 0.0);
    }
    return DOut(u.vp * vec4<f32>(pos, 1.0), col.a);
}
@fragment fn fs_depth(i: DOut) -> @location(0) vec4<f32> {
    // What has faded away hides nothing (as in the scene).
    if i.a > 1.5 && (i.a > 3.5 || i.a < 2.5) && ghost_amount() > 0.5 {
        discard;
    }
    return vec4<f32>(0.0);
}
@vertex fn vs_mark(@location(0) pos: vec3<f32>, @location(1) nrm: vec3<f32>, @location(2) col: vec4<f32>, @builtin(instance_index) glow: u32) -> MOut {
    // A hair nearer than the surface it is on.
    return MOut(u.vp * vec4<f32>(mix(pos, u.eye.xyz, 1.5e-4), 1.0), glow);
}
@fragment fn fs_shown(i: MOut) -> @location(0) vec4<f32> {
    return vec4<f32>(f32(i.glow == 0u), f32(i.glow == 1u), f32(i.glow == 2u), 0.0);
}
@fragment fn fs_whole(i: MOut) -> @location(0) vec4<f32> { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }
"#;

const GLOW: &str = r#"
@group(1) @binding(0) var mask: texture_2d<f32>;
@group(1) @binding(1) var smp: sampler;
struct GOut { @builtin(position) p: vec4<f32> }
@vertex fn vs_glow(@builtin(vertex_index) i: u32) -> GOut {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return GOut(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0));
}
fn at(p: vec2<f32>) -> vec4<f32> { return textureSampleLevel(mask, smp, p / u.view.xy, 0.0); }
// How much of a pixel is within `r` pixels of each kind of mark.
fn near(p: vec2<f32>, r: f32) -> vec4<f32> {
    var m = at(p);
    for (var k = 0; k < 24; k++) {
        let t = f32(k) * 0.26179939;
        let d = vec2<f32>(cos(t), sin(t));
        m = max(m, at(p + d * r));
        if (k & 1) == 0 {
            m = max(m, at(p + d * r * 0.55));
        }
    }
    return m;
}
fn over(under: vec4<f32>, c: vec3<f32>, a: f32) -> vec4<f32> { return under * (1.0 - a) + vec4<f32>(c * a, a); }
fn one(under: vec4<f32>, own: f32, line: f32, edge: f32, tint: vec4<f32>, col: vec4<f32>) -> vec4<f32> {
    var c = over(under, u.edge0.rgb, u.edge0.a * edge * (1.0 - own));
    c = over(c, col.rgb, line * (1.0 - own));
    return over(c, tint.rgb, tint.a * own);
}
@fragment fn fs_glow(i: GOut) -> @location(0) vec4<f32> {
    let p = i.p.xy;
    let s = u.view.z;
    // (A selection's line with its edge is the widest.)
    let any = near(p, (u.selected1.w + u.edge1.x) * s);
    if max(max(any.r, any.g), max(any.b, any.a)) <= 0.0 {
        discard;
    }
    let own = (at(p) * 4.0 + at(p + vec2<f32>(0.7, 0.0)) + at(p - vec2<f32>(0.7, 0.0)) + at(p + vec2<f32>(0.0, 0.7)) + at(p - vec2<f32>(0.0, 0.7))) / 8.0;
    var c = vec4<f32>(0.0);
    if any.g > 0.0 {
        c = one(c, own.g, near(p, u.hovered1.w * s).g, 0.0, u.hovered0, u.hovered1);
    }
    if any.b > 0.0 {
        c = one(c, own.b, near(p, u.invalid1.w * s).b, 0.0, u.invalid0, u.invalid1);
    }
    if any.r + any.a > 0.0 {
        let line = near(p, u.selected1.w * s);
        // Round what is hidden, faintly.
        c = over(c, u.selected1.rgb, u.edge1.y * line.a * (1.0 - own.a) * (1.0 - line.r));
        // (A whole bin, which shows through what hides it, is tinted less than a part of one. On
        // what can't be where it is the red stays.)
        let tint = vec4<f32>(u.selected0.rgb, mix(u.selected0.a, u.edge1.z, own.a) * (1.0 - own.b));
        c = one(c, own.r, line.r, any.r, tint, u.selected1);
    }
    return c;
}
"#;

const BLIT: &str = r#"
@group(0) @binding(0) var img: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;
struct Out { @builtin(position) p: vec4<f32>, @location(0) uv: vec2<f32> }
@vertex fn vs(@builtin(vertex_index) i: u32) -> Out {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return Out(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}
@fragment fn fs_enc(i: Out) -> @location(0) vec4<f32> { return vec4<f32>(textureSample(img, smp, i.uv).rgb, 1.0); }
@fragment fn fs_lin(i: Out) -> @location(0) vec4<f32> { return vec4<f32>(pow(textureSample(img, smp, i.uv).rgb, vec3<f32>(2.2)), 1.0); }
"#;

const UNIFORM_FLOATS: usize = 32 + 4 * 20;

struct Targets {
    size: [u32; 2],
    msaa: g::TextureView,
    depth: g::TextureView,
    resolved: g::TextureView,
    group: g::BindGroup,
    /// Where highlighted things show, with a depth buffer of its own; made once one is.
    mask: Option<(g::TextureView, g::TextureView, g::BindGroup)>,
}

struct Buf {
    buf: g::Buffer,
    cap: usize,
    len: usize,
}

/// One frame's geometry on the GPU: triangles, soft quads, lines.
#[derive(Default)]
struct Bufs {
    tris: Option<Buf>,
    soft: Option<Buf>,
    lines: Option<Buf>,
}

struct Gpu {
    key: DeviceKey,
    sheet: g::RenderPipeline,
    scene: g::RenderPipeline,
    soft: g::RenderPipeline,
    cover: g::RenderPipeline,
    lines: g::RenderPipeline,
    depth: g::RenderPipeline,
    shown: g::RenderPipeline,
    whole: g::RenderPipeline,
    glow: g::RenderPipeline,
    blit_module: g::ShaderModule,
    blit_layout: g::BindGroupLayout,
    blit: HashMap<(g::TextureFormat, bool), g::RenderPipeline>,
    uniforms: g::Buffer,
    scene_group: g::BindGroup,
    sampler: g::Sampler,
    targets: Option<Targets>,
    fixed: Bufs,
    fixed_key: Option<u64>,
    live: Bufs,
}

fn vertex_buffer(device: &g::Device, bytes: u64) -> g::Buffer {
    device.create_buffer(&g::BufferDescriptor {
        label: Some("scene verts"),
        size: bytes.max(64),
        usage: g::BufferUsages::VERTEX | g::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn attr(format: g::VertexFormat, offset: u64, shader_location: u32) -> g::VertexAttribute {
    g::VertexAttribute { format, offset, shader_location }
}

const ALPHA: g::BlendState = g::BlendState {
    color: g::BlendComponent {
        src_factor: g::BlendFactor::SrcAlpha,
        dst_factor: g::BlendFactor::OneMinusSrcAlpha,
        operation: g::BlendOperation::Add,
    },
    alpha: g::BlendComponent::OVER,
};

impl Gpu {
    fn new(device: &g::Device, key: DeviceKey) -> Gpu {
        rune::gpu::register_wgsl_compiler();
        let module = |label: &str, src: &str| {
            device.create_shader_module(g::ShaderModuleDescriptor {
                label: Some(label),
                source: g::ShaderSource::Wgsl(format!("{UNIFORMS}{src}").into()),
            })
        };
        let bgl = device.create_bind_group_layout(&g::BindGroupLayoutDescriptor {
            label: None,
            entries: &[g::BindGroupLayoutEntry {
                binding: 0,
                visibility: g::ShaderStages::VERTEX_FRAGMENT,
                count: None,
                ty: g::BindingType::Buffer {
                    ty: g::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            }],
        });
        let layout = device.create_pipeline_layout(&g::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline_in = |layout: &g::PipelineLayout,
                           label: &str,
                           m: &g::ShaderModule,
                           vs: &str,
                           fs: &str,
                           buffers: &[Option<g::VertexBufferLayout<'_>>],
                           blend: Option<g::BlendState>,
                           writes: g::ColorWrites,
                           depth_write: bool,
                           compare: g::CompareFunction| {
            device.create_render_pipeline(&g::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: g::VertexState {
                    module: m,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers,
                },
                fragment: Some(g::FragmentState {
                    module: m,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(g::ColorTargetState { format: COLOR, blend, write_mask: writes })],
                }),
                primitive: g::PrimitiveState { topology: g::PrimitiveTopology::TriangleList, ..Default::default() },
                depth_stencil: Some(g::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(compare),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: g::MultisampleState { count: MSAA, ..Default::default() },
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = |label: &str,
                        m: &g::ShaderModule,
                        vs: &str,
                        fs: &str,
                        buffers: &[Option<g::VertexBufferLayout<'_>>],
                        blend: Option<g::BlendState>,
                        depth_write: bool,
                        compare: g::CompareFunction| {
            pipeline_in(&layout, label, m, vs, fs, buffers, blend, g::ColorWrites::ALL, depth_write, compare)
        };
        let tri_attrs = [
            attr(g::VertexFormat::Float32x3, 0, 0),
            attr(g::VertexFormat::Float32x3, 12, 1),
            attr(g::VertexFormat::Float32x4, 24, 2),
        ];
        let scene_m = module("scene", SCENE);
        let scene = pipeline(
            "scene",
            &scene_m,
            "vs",
            "fs",
            &[Some(g::VertexBufferLayout {
                array_stride: std::mem::size_of::<Vertex>() as u64,
                step_mode: g::VertexStepMode::Vertex,
                attributes: &tri_attrs,
            })],
            None,
            true,
            g::CompareFunction::Greater,
        );
        let cover_m = module("covers", COVER);
        let cover = pipeline_in(
            &layout,
            "covers",
            &cover_m,
            "vs_cover",
            "fs_cover",
            &[Some(g::VertexBufferLayout {
                array_stride: std::mem::size_of::<Vertex>() as u64,
                step_mode: g::VertexStepMode::Vertex,
                attributes: &tri_attrs,
            })],
            None,
            g::ColorWrites::empty(),
            true,
            g::CompareFunction::Greater,
        );
        let sheet_m = module("sheet", SHEET);
        let sheet = pipeline("sheet", &sheet_m, "vs_sheet", "fs_sheet", &[], None, false, g::CompareFunction::Always);
        let soft_attrs = [
            attr(g::VertexFormat::Float32x3, 0, 0),
            attr(g::VertexFormat::Float32, 12, 1),
            attr(g::VertexFormat::Float32x2, 16, 2),
            attr(g::VertexFormat::Float32x2, 24, 3),
            attr(g::VertexFormat::Float32x4, 32, 4),
        ];
        let soft_m = module("soft", SOFT);
        let soft = pipeline(
            "soft",
            &soft_m,
            "vs_soft",
            "fs_soft",
            &[Some(g::VertexBufferLayout {
                array_stride: std::mem::size_of::<Soft>() as u64,
                step_mode: g::VertexStepMode::Vertex,
                attributes: &soft_attrs,
            })],
            Some(ALPHA),
            false,
            g::CompareFunction::GreaterEqual,
        );
        let line_attrs = [
            attr(g::VertexFormat::Float32x3, 0, 0),
            attr(g::VertexFormat::Float32, 12, 1),
            attr(g::VertexFormat::Float32x3, 16, 2),
            attr(g::VertexFormat::Uint32, 28, 3),
            attr(g::VertexFormat::Float32x3, 32, 4),
            attr(g::VertexFormat::Float32, 44, 5),
            attr(g::VertexFormat::Float32x3, 48, 6),
            attr(g::VertexFormat::Float32, 60, 7),
            attr(g::VertexFormat::Float32x4, 64, 8),
        ];
        let lines_m = module("lines", LINES);
        let lines = pipeline(
            "lines",
            &lines_m,
            "vs_line",
            "fs_line",
            &[Some(g::VertexBufferLayout {
                array_stride: std::mem::size_of::<Line>() as u64,
                step_mode: g::VertexStepMode::Instance,
                attributes: &line_attrs,
            })],
            Some(ALPHA),
            false,
            g::CompareFunction::GreaterEqual,
        );
        let mask_m = module("highlight mask", MASK);
        let masking = |label: &str,
                       vs: &str,
                       fs: &str,
                       writes: g::ColorWrites,
                       depth_write: bool,
                       compare: g::CompareFunction| {
            let most = g::BlendComponent {
                src_factor: g::BlendFactor::One,
                dst_factor: g::BlendFactor::One,
                operation: g::BlendOperation::Max,
            };
            device.create_render_pipeline(&g::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: g::VertexState {
                    module: &mask_m,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[Some(g::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: g::VertexStepMode::Vertex,
                        attributes: &tri_attrs,
                    })],
                },
                fragment: Some(g::FragmentState {
                    module: &mask_m,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(g::ColorTargetState {
                        format: COLOR,
                        blend: Some(g::BlendState { color: most, alpha: most }),
                        write_mask: writes,
                    })],
                }),
                primitive: g::PrimitiveState { topology: g::PrimitiveTopology::TriangleList, ..Default::default() },
                depth_stencil: Some(g::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(compare),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        use g::{ColorWrites as W, CompareFunction as C};
        let depth = masking("highlight depth", "vs_depth", "fs_depth", W::empty(), true, C::Greater);
        let shown = masking("highlight shown", "vs_mark", "fs_shown", W::ALL, false, C::GreaterEqual);
        let whole = masking("highlight whole", "vs_mark", "fs_whole", W::ALL, false, C::Always);
        let uniforms = device.create_buffer(&g::BufferDescriptor {
            label: None,
            size: (UNIFORM_FLOATS * 4) as u64,
            usage: g::BufferUsages::UNIFORM | g::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let scene_group = device.create_bind_group(&g::BindGroupDescriptor {
            label: None,
            layout: &bgl,
            entries: &[g::BindGroupEntry { binding: 0, resource: uniforms.as_entire_binding() }],
        });
        let blit_module = device.create_shader_module(g::ShaderModuleDescriptor {
            label: Some("blit"),
            source: g::ShaderSource::Wgsl(BLIT.into()),
        });
        let entry =
            |binding, ty| g::BindGroupLayoutEntry { binding, visibility: g::ShaderStages::FRAGMENT, ty, count: None };
        let blit_layout = device.create_bind_group_layout(&g::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                entry(
                    0,
                    g::BindingType::Texture {
                        sample_type: g::TextureSampleType::Float { filterable: true },
                        view_dimension: g::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(1, g::BindingType::Sampler(g::SamplerBindingType::Filtering)),
            ],
        });
        let glow_m = module("highlights", GLOW);
        let glow_layout = device.create_pipeline_layout(&g::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&bgl), Some(&blit_layout)],
            immediate_size: 0,
        });
        let glow = pipeline_in(
            &glow_layout,
            "highlights",
            &glow_m,
            "vs_glow",
            "fs_glow",
            &[],
            Some(g::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            W::ALL,
            false,
            C::Always,
        );
        let sampler = device.create_sampler(&g::SamplerDescriptor {
            mag_filter: g::FilterMode::Linear,
            min_filter: g::FilterMode::Linear,
            ..Default::default()
        });
        Gpu {
            key,
            sheet,
            scene,
            soft,
            cover,
            lines,
            depth,
            shown,
            whole,
            glow,
            blit_module,
            blit_layout,
            blit: HashMap::new(),
            uniforms,
            scene_group,
            sampler,
            targets: None,
            fixed: Bufs::default(),
            fixed_key: None,
            live: Bufs::default(),
        }
    }

    /// Makes the highlights' mask, the size of the targets.
    fn ensure_mask(&mut self, device: &g::Device) {
        let Some(t) = self.targets.as_mut().filter(|t| t.mask.is_none()) else { return };
        let tex = |format, usage| {
            device
                .create_texture(&g::TextureDescriptor {
                    label: Some("highlight mask"),
                    size: g::Extent3d { width: t.size[0], height: t.size[1], depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: g::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let mask = tex(COLOR, g::TextureUsages::RENDER_ATTACHMENT | g::TextureUsages::TEXTURE_BINDING);
        let depth = tex(DEPTH, g::TextureUsages::RENDER_ATTACHMENT);
        let group = device.create_bind_group(&g::BindGroupDescriptor {
            label: None,
            layout: &self.blit_layout,
            entries: &[
                g::BindGroupEntry { binding: 0, resource: g::BindingResource::TextureView(&mask) },
                g::BindGroupEntry { binding: 1, resource: g::BindingResource::Sampler(&self.sampler) },
            ],
        });
        t.mask = Some((mask, depth, group));
    }

    fn ensure_targets(&mut self, device: &g::Device, size: [u32; 2]) {
        if self.targets.as_ref().is_none_or(|t| t.size != size) {
            let tex = |format, samples, usage| {
                device
                    .create_texture(&g::TextureDescriptor {
                        label: None,
                        size: g::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: samples,
                        dimension: g::TextureDimension::D2,
                        format,
                        usage,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            };
            let resolved = tex(COLOR, 1, g::TextureUsages::RENDER_ATTACHMENT | g::TextureUsages::TEXTURE_BINDING);
            let group = device.create_bind_group(&g::BindGroupDescriptor {
                label: None,
                layout: &self.blit_layout,
                entries: &[
                    g::BindGroupEntry { binding: 0, resource: g::BindingResource::TextureView(&resolved) },
                    g::BindGroupEntry { binding: 1, resource: g::BindingResource::Sampler(&self.sampler) },
                ],
            });
            let msaa = tex(COLOR, MSAA, g::TextureUsages::RENDER_ATTACHMENT);
            let depth = tex(DEPTH, MSAA, g::TextureUsages::RENDER_ATTACHMENT);
            self.targets = Some(Targets { size, msaa, depth, resolved, group, mask: None });
        }
    }

    fn blit_for(&mut self, device: &g::Device, format: g::TextureFormat, linear: bool) -> &g::RenderPipeline {
        let (module, bgl) = (&self.blit_module, &self.blit_layout);
        self.blit.entry((format, linear)).or_insert_with(|| {
            let layout = device.create_pipeline_layout(&g::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(bgl)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&g::RenderPipelineDescriptor {
                label: Some("blit"),
                layout: Some(&layout),
                vertex: g::VertexState {
                    module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(g::FragmentState {
                    module,
                    entry_point: Some(if linear { "fs_lin" } else { "fs_enc" }),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        })
    }
}

/// Uploads `items` into `slot`, growing the buffer when it is too small.
fn upload<S, T: bytemuck::Pod>(f: &mut Frame<'_, S>, slot: &mut Option<Buf>, items: &[T]) {
    if slot.as_ref().is_none_or(|b| b.cap < items.len()) {
        let cap = items.len().next_power_of_two().max(256);
        *slot = Some(Buf { buf: vertex_buffer(f.device, (cap * std::mem::size_of::<T>()) as u64), cap, len: 0 });
    }
    let b = slot.as_mut().unwrap();
    if !items.is_empty() {
        f.write_buffer(&b.buf, 0, bytemuck::cast_slice(items));
    }
    b.len = items.len();
}

fn upload_all<S>(f: &mut Frame<'_, S>, bufs: &mut Bufs, data: &SceneData) {
    upload(f, &mut bufs.tris, &data.tris);
    upload(f, &mut bufs.soft, &data.soft);
    upload(f, &mut bufs.lines, &data.lines);
}

/// The pixels [x, y, w, h] of a view `size` that hold `boxes` (world corners) and `by` more round
/// them; none if they are out of view.
fn pixels(vp: Mat4, size: [u32; 2], by: f32, boxes: impl Iterator<Item = ([f32; 3], [f32; 3])>) -> Option<[u32; 4]> {
    let full = Vec2::new(size[0] as f32, size[1] as f32);
    let (mut lo, mut hi) = (Vec2::INFINITY, Vec2::NEG_INFINITY);
    for (a, b) in boxes {
        for k in 0..8 {
            let p = vp * Vec4::from_array([[a, b][k & 1][0], [a, b][k >> 1 & 1][1], [a, b][k >> 2][2], 1.0]);
            if p.w < 1e-3 {
                // Behind the eye: it may be anywhere.
                return Some([0, 0, size[0], size[1]]);
            }
            let p = (Vec2::new(p.x, -p.y) / p.w * 0.5 + 0.5) * full;
            (lo, hi) = (lo.min(p), hi.max(p));
        }
    }
    let (lo, hi) = ((lo - by).floor().max(Vec2::ZERO), (hi + by).ceil().min(full));
    (hi.x > lo.x && hi.y > lo.y).then_some([lo.x as u32, lo.y as u32, (hi.x - lo.x) as u32, (hi.y - lo.y) as u32])
}

/// The view the scene is drawn for this frame.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub view_proj: Mat4,
    pub eye: Vec3,
}

/// Where the drafting grid lies on the ground, in drawer millimetres: it continues the
/// baseplate's cells past the drawer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
    /// A major line crossing (a baseplate cell's corner), in drawer x and depth.
    pub origin: [f32; 2],
    /// A minor line crossing: the same as `origin`, or where a bin's divider snaps start.
    pub minor_origin: [f32; 2],
    /// Major lines (a cell's pitch) and minor lines.
    pub major: f32,
    pub minor: f32,
    /// The plane's height.
    pub y: f32,
    /// The grid fades out beyond `radius` (fully by 2.6 times it) from `center`.
    pub center: [f32; 2],
    pub radius: f32,
}

impl Default for Ground {
    fn default() -> Self {
        Ground {
            origin: [0.0; 2],
            minor_origin: [0.0; 2],
            major: 42.0,
            minor: 21.0,
            y: 0.0,
            center: [0.0; 2],
            radius: 400.0,
        }
    }
}

/// A 3D viewport painted at one Rune effect slot.
pub struct Viewport3d {
    pub style: SceneStyle,
    pub ground: Ground,
    /// How far geometry marked as ghostable (see `Scene::ghostable`) fades into the sheet:
    /// 0 drawn normally, 1 a faint ghost.
    pub ghost: f32,
    gpu: Option<Gpu>,
    slot_px: Option<[u32; 2]>,
    scale: f32,
    resized: bool,
}

impl Default for Viewport3d {
    fn default() -> Self {
        Viewport3d {
            style: SceneStyle::BLUEPRINT,
            ground: Ground::default(),
            ghost: 0.0,
            gpu: None,
            slot_px: None,
            scale: 2.0,
            resized: false,
        }
    }
}

impl Viewport3d {
    /// The slot's size in device pixels, as last painted.
    pub fn size_px(&self) -> Option<[u32; 2]> {
        self.slot_px
    }

    /// Device pixels per point at the slot, as last painted.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// The slot's size in points, as last painted.
    pub fn size_pt(&self) -> Option<[f32; 2]> {
        self.slot_px.map(|[w, h]| [w as f32 / self.scale, h as f32 / self.scale])
    }

    /// Whether the slot changed size on the last frame (draw another).
    pub fn take_resized(&mut self) -> bool {
        std::mem::take(&mut self.resized)
    }

    /// Draws one frame: `fixed` geometry is rebuilt only when `fixed_key` changes, `live` every
    /// frame. `view` gets the slot's aspect ratio. Draws Rune's UI too (`draw_with`).
    pub fn render<S>(
        &mut self,
        f: &mut Frame<'_, S>,
        slot: u32,
        view: impl FnOnce(f32) -> View,
        fixed_key: u64,
        fixed: impl FnOnce() -> SceneData,
        live: &SceneData,
    ) {
        if self.gpu.as_ref().map(|g| g.key) != Some(f.device_key()) {
            self.gpu = Some(Gpu::new(f.device, f.device_key()));
        }
        let size = self.slot_px.unwrap_or([f.size.0.max(1), f.size.1.max(1)]);
        let v = view(size[0] as f32 / size[1] as f32);
        let st = &self.style;
        let light = Vec3::new(st.light[0], st.light[1], -st.light[2]).normalize_or_zero();
        let mut u = [0f32; UNIFORM_FLOATS];
        u[..16].copy_from_slice(&v.view_proj.to_cols_array());
        u[16..32].copy_from_slice(&v.view_proj.inverse().to_cols_array());
        let gr = self.ground;
        let tint = |h: &Highlight| h.tint;
        let line = |h: &Highlight| [h.line.col[0], h.line.col[1], h.line.col[2], h.line.width];
        let rows: [[f32; 4]; 20] = [
            [v.eye.x, v.eye.y, v.eye.z, self.ghost.clamp(0.0, 1.0)],
            [light.x, light.y, light.z, st.shade],
            [st.ghost_bg[0], st.ghost_bg[1], st.ghost_bg[2], st.ghost_keep],
            [size[0] as f32, size[1] as f32, self.scale, st.gain],
            st.sheet[0],
            st.sheet[1],
            st.sheet[2],
            st.grid_minor,
            st.grid_major,
            [gr.origin[0], gr.origin[1], gr.major.max(1e-3), gr.minor.max(1e-3)],
            [gr.y, gr.center[0], gr.center[1], gr.radius.max(1.0)],
            [gr.minor_origin[0], gr.minor_origin[1], 0.0, 0.0],
            tint(&st.selected),
            line(&st.selected),
            tint(&st.hovered),
            line(&st.hovered),
            tint(&st.invalid),
            line(&st.invalid),
            st.highlight_edge.col,
            [st.highlight_edge.width, st.highlight_hidden, st.selected_bin_tint, 0.0],
        ];
        for (k, r) in rows.iter().enumerate() {
            u[32 + k * 4..36 + k * 4].copy_from_slice(r);
        }
        let gpu = self.gpu.as_mut().unwrap();
        f.write_buffer(&gpu.uniforms, 0, bytemuck::cast_slice(&u));
        if gpu.fixed_key != Some(fixed_key) || gpu.fixed.tris.is_none() {
            let d = fixed();
            upload_all(f, &mut gpu.fixed, &d);
            gpu.fixed_key = Some(fixed_key);
        }
        upload_all(f, &mut gpu.live, live);
        let device = f.device;
        gpu.ensure_targets(device, size);
        let widest = st.selected.line.width.max(st.hovered.line.width).max(st.invalid.line.width);
        let by = (widest + st.highlight_edge.width) * self.scale + 2.0;
        let lit = pixels(v.view_proj, size, by, live.lit.iter().map(|l| (l.lo, l.hi))).filter(|_| !live.lit.is_empty());
        if lit.is_some() {
            gpu.ensure_mask(device);
        }
        let draw = |pass: &mut g::RenderPass<'_>, b: Option<&Buf>, instanced: bool| {
            let Some(b) = b.filter(|b| b.len > 0) else { return };
            pass.set_vertex_buffer(0, b.buf.slice(..));
            if instanced {
                pass.draw(0..6, 0..b.len as u32);
            } else {
                pass.draw(0..b.len as u32, 0..1);
            }
        };
        let lit = lit.zip(gpu.targets.as_ref().and_then(|t| t.mask.as_ref()));
        if let Some(([x, y, w, h], (mask, depth, _))) = lit {
            let mut pass = f.encoder.begin_render_pass(&g::RenderPassDescriptor {
                label: Some("highlight mask"),
                color_attachments: &[Some(g::RenderPassColorAttachment {
                    view: mask,
                    depth_slice: None,
                    resolve_target: None,
                    ops: g::Operations { load: g::LoadOp::Clear(g::Color::TRANSPARENT), store: g::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(g::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(g::Operations { load: g::LoadOp::Clear(0.0), store: g::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_scissor_rect(x, y, w, h);
            pass.set_bind_group(0, &gpu.scene_group, &[]);
            pass.set_pipeline(&gpu.depth);
            draw(&mut pass, gpu.fixed.tris.as_ref(), false);
            draw(&mut pass, gpu.live.tris.as_ref(), false);
            for l in &live.lit {
                let kind = match l.glow {
                    Glow::Selected => 0,
                    Glow::Hovered => 1,
                    Glow::Invalid => 2,
                };
                pass.set_pipeline(&gpu.shown);
                pass.draw(l.tris.clone(), kind..kind + 1);
                if l.through {
                    pass.set_pipeline(&gpu.whole);
                    pass.draw(l.tris.clone(), kind..kind + 1);
                }
            }
        }
        {
            let t = gpu.targets.as_ref().unwrap();
            let mut pass = f.encoder.begin_render_pass(&g::RenderPassDescriptor {
                label: Some("scene"),
                color_attachments: &[Some(g::RenderPassColorAttachment {
                    view: &t.msaa,
                    depth_slice: None,
                    resolve_target: Some(&t.resolved),
                    ops: g::Operations {
                        load: g::LoadOp::Clear(g::Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }),
                        store: g::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(g::RenderPassDepthStencilAttachment {
                    view: &t.depth,
                    depth_ops: Some(g::Operations { load: g::LoadOp::Clear(0.0), store: g::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &gpu.scene_group, &[]);
            pass.set_pipeline(&gpu.sheet);
            pass.draw(0..3, 0..1);
            pass.set_pipeline(&gpu.scene);
            draw(&mut pass, gpu.fixed.tris.as_ref(), false);
            draw(&mut pass, gpu.live.tris.as_ref(), false);
            pass.set_pipeline(&gpu.soft);
            draw(&mut pass, gpu.fixed.soft.as_ref(), false);
            draw(&mut pass, gpu.live.soft.as_ref(), false);
            if let Some(([x, y, w, h], (.., group))) = lit {
                pass.set_scissor_rect(x, y, w, h);
                pass.set_pipeline(&gpu.glow);
                pass.set_bind_group(1, group, &[]);
                pass.draw(0..3, 0..1);
                pass.set_scissor_rect(0, 0, size[0], size[1]);
            }
            if let Some(b) = gpu.live.tris.as_ref().filter(|_| !live.covers.is_empty()) {
                pass.set_pipeline(&gpu.cover);
                pass.set_vertex_buffer(0, b.buf.slice(..));
                for c in &live.covers {
                    let room = (c.room.max(0.0) * 10.0) as u32;
                    pass.draw(c.tris.clone(), room..room + 1);
                }
            }
            pass.set_pipeline(&gpu.lines);
            draw(&mut pass, gpu.fixed.lines.as_ref(), true);
            draw(&mut pass, gpu.live.lines.as_ref(), true);
        }
        let clear_ui = f.rt.clear_color();
        f.prepare_ui();
        let mut seen = None;
        f.ui.draw_with(f.encoder, f.target, clear_ui, &mut |pass, site| {
            if site.mark != slot {
                return;
            }
            let [x, y, w, h] = site.instance.rect;
            seen = Some(([w.round().max(1.0) as u32, h.round().max(1.0) as u32], site.scale));
            let pipeline = gpu.blit_for(device, site.format, !site.srgb_blend) as *const g::RenderPipeline;
            // SAFETY: the pipeline lives in gpu.blit, which is not touched again in this hook call.
            #[allow(unsafe_code)]
            pass.set_pipeline(unsafe { &*pipeline });
            pass.set_bind_group(0, &gpu.targets.as_ref().unwrap().group, &[]);
            pass.set_viewport(x - site.origin[0], y - site.origin[1], w, h, 0.0, 1.0);
            pass.draw(0..3, 0..1);
        });
        if let Some((px, scale)) = seen
            && (Some(px) != self.slot_px || (scale - self.scale).abs() > 1e-3)
        {
            self.slot_px = Some(px);
            self.scale = scale.max(0.5);
            self.resized = true;
        }
    }

    pub fn release_gpu(&mut self) {
        self.gpu = None;
    }
}
