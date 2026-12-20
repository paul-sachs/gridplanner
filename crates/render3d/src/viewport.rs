//! Renders the scene into an offscreen 4× MSAA colour + depth target before Rune's pass, then
//! blits it into the effect slot from inside `Renderer::draw_with`.

use std::collections::HashMap;

use glam::Mat4;
use rune::compose::{DeviceKey, Frame};
use rune::wgpu as g;

use crate::Vertex;

const MSAA: u32 = 4;
const DEPTH: g::TextureFormat = g::TextureFormat::Depth32Float;
const COLOR: g::TextureFormat = g::TextureFormat::Rgba8Unorm;
const STRIDE: u64 = std::mem::size_of::<Vertex>() as u64;

const SCENE: &str = r#"
struct U { vp: mat4x4<f32>, light: vec4<f32> }
@group(0) @binding(0) var<uniform> u: U;
struct VOut { @builtin(position) p: vec4<f32>, @location(0) n: vec3<f32>, @location(1) c: vec4<f32> }
@vertex fn vs(@location(0) pos: vec3<f32>, @location(1) nrm: vec3<f32>, @location(2) col: vec4<f32>) -> VOut {
    return VOut(u.vp * vec4<f32>(pos, 1.0), nrm, col);
}
@fragment fn fs(i: VOut) -> @location(0) vec4<f32> {
    var c = i.c.rgb;
    // Alpha: 0 unlit, 1 lit; 2 and 3 the same but fading toward the background by u.light.w;
    // 4 and 5 fading too, then dropping out halfway, as unlit ghosts (lines) always do.
    let ghost = i.c.a > 1.5;
    let drop = i.c.a > 3.5;
    let a = i.c.a - select(0.0, select(2.0, 4.0, drop), ghost);
    if ghost && (drop || a < 0.5) && u.light.w > 0.5 {
        discard;
    }
    if a > 0.5 {
        let n = normalize(i.n);
        let key = abs(dot(n, normalize(u.light.xyz)));
        let fill = max(dot(n, normalize(vec3<f32>(-0.4, 0.3, -0.6))), 0.0);
        let sky = 0.5 + 0.5 * n.y;
        c = c * (0.22 + 0.55 * key + 0.15 * fill + 0.15 * sky);
    }
    if ghost {
        c = mix(c, vec3<f32>(0.0045, 0.0051, 0.0063), u.light.w * 0.82);
    }
    return vec4<f32>(pow(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2)), 1.0);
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

struct Targets {
    size: [u32; 2],
    msaa: g::TextureView,
    depth: g::TextureView,
    resolved: g::TextureView,
    group: g::BindGroup,
}

struct Buf {
    buf: g::Buffer,
    cap: usize,
    len: usize,
}

struct Gpu {
    key: DeviceKey,
    scene: g::RenderPipeline,
    blit_module: g::ShaderModule,
    blit_layout: g::BindGroupLayout,
    blit: HashMap<(g::TextureFormat, bool), g::RenderPipeline>,
    uniforms: g::Buffer,
    scene_group: g::BindGroup,
    sampler: g::Sampler,
    targets: Option<Targets>,
    fixed: Option<Buf>,
    fixed_key: Option<u64>,
    live: Option<Buf>,
}

fn vertex_buffer(device: &g::Device, cap: usize) -> g::Buffer {
    device.create_buffer(&g::BufferDescriptor {
        label: Some("scene verts"),
        size: (cap.max(1) as u64) * STRIDE,
        usage: g::BufferUsages::VERTEX | g::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

impl Gpu {
    fn new(device: &g::Device, key: DeviceKey) -> Gpu {
        rune::gpu::register_wgsl_compiler();
        let module = device.create_shader_module(g::ShaderModuleDescriptor {
            label: Some("scene"),
            source: g::ShaderSource::Wgsl(SCENE.into()),
        });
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
        let attrs = [
            g::VertexAttribute { format: g::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
            g::VertexAttribute { format: g::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
            g::VertexAttribute { format: g::VertexFormat::Float32x4, offset: 24, shader_location: 2 },
        ];
        let scene = device.create_render_pipeline(&g::RenderPipelineDescriptor {
            label: Some("scene"),
            layout: Some(&layout),
            vertex: g::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(g::VertexBufferLayout {
                    array_stride: STRIDE,
                    step_mode: g::VertexStepMode::Vertex,
                    attributes: &attrs,
                })],
            },
            fragment: Some(g::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(COLOR.into())],
            }),
            primitive: g::PrimitiveState { topology: g::PrimitiveTopology::TriangleList, ..Default::default() },
            depth_stencil: Some(g::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(g::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: g::MultisampleState { count: MSAA, ..Default::default() },
            multiview_mask: None,
            cache: None,
        });
        let uniforms = device.create_buffer(&g::BufferDescriptor {
            label: None,
            size: 80,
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
        let sampler = device.create_sampler(&g::SamplerDescriptor {
            mag_filter: g::FilterMode::Linear,
            min_filter: g::FilterMode::Linear,
            ..Default::default()
        });
        Gpu {
            key,
            scene,
            blit_module,
            blit_layout,
            blit: HashMap::new(),
            uniforms,
            scene_group,
            sampler,
            targets: None,
            fixed: None,
            fixed_key: None,
            live: None,
        }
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
            self.targets = Some(Targets { size, msaa, depth, resolved, group });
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

/// Uploads \`verts\` into \`slot\`, growing the buffer when it is too small.
fn upload<S>(f: &mut Frame<'_, S>, slot: &mut Option<Buf>, verts: &[Vertex]) {
    if slot.as_ref().is_none_or(|b| b.cap < verts.len()) {
        let cap = verts.len().next_power_of_two().max(1024);
        *slot = Some(Buf { buf: vertex_buffer(f.device, cap), cap, len: 0 });
    }
    let b = slot.as_mut().unwrap();
    if !verts.is_empty() {
        f.write_buffer(&b.buf, 0, bytemuck::cast_slice(verts));
    }
    b.len = verts.len();
}

/// A 3D viewport painted at one Rune effect slot.
pub struct Viewport3d {
    /// Background colour behind the scene (linear RGB).
    pub clear: [f64; 3],
    /// How far geometry marked as ghostable (see `Scene::ghostable`) fades into the background:
    /// 0 drawn normally, 1 a faint ghost.
    pub ghost: f32,
    gpu: Option<Gpu>,
    slot_px: Option<[u32; 2]>,
    resized: bool,
}

impl Default for Viewport3d {
    fn default() -> Self {
        Viewport3d { clear: [0.08, 0.085, 0.10], ghost: 0.0, gpu: None, slot_px: None, resized: false }
    }
}

impl Viewport3d {
    /// The slot's size in device pixels, as last painted.
    pub fn size_px(&self) -> Option<[u32; 2]> {
        self.slot_px
    }

    /// Whether the slot changed size on the last frame (draw another).
    pub fn take_resized(&mut self) -> bool {
        std::mem::take(&mut self.resized)
    }

    /// Draws one frame: \`fixed\` geometry is rebuilt only when \`fixed_key\` changes, \`live\` every
    /// frame. \`view_proj\` gets the slot's aspect ratio. Draws Rune's UI too (\`draw_with\`).
    pub fn render<S>(
        &mut self,
        f: &mut Frame<'_, S>,
        slot: u32,
        view_proj: impl FnOnce(f32) -> Mat4,
        fixed_key: u64,
        fixed: impl FnOnce() -> Vec<Vertex>,
        live: &[Vertex],
    ) {
        if self.gpu.as_ref().map(|g| g.key) != Some(f.device_key()) {
            self.gpu = Some(Gpu::new(f.device, f.device_key()));
        }
        let size = self.slot_px.unwrap_or([f.size.0.max(1), f.size.1.max(1)]);
        let vp = view_proj(size[0] as f32 / size[1] as f32);
        let mut u = [0f32; 20];
        u[..16].copy_from_slice(&vp.to_cols_array());
        u[16..20].copy_from_slice(&[0.45, 0.9, 0.3, self.ghost.clamp(0.0, 1.0)]);
        let clear = self.clear;
        let gpu = self.gpu.as_mut().unwrap();
        f.write_buffer(&gpu.uniforms, 0, bytemuck::cast_slice(&u));
        if gpu.fixed_key != Some(fixed_key) || gpu.fixed.is_none() {
            let v = fixed();
            upload(f, &mut gpu.fixed, &v);
            gpu.fixed_key = Some(fixed_key);
        }
        upload(f, &mut gpu.live, live);
        let device = f.device;
        gpu.ensure_targets(device, size);
        {
            let t = gpu.targets.as_ref().unwrap();
            let mut pass = f.encoder.begin_render_pass(&g::RenderPassDescriptor {
                label: Some("scene"),
                color_attachments: &[Some(g::RenderPassColorAttachment {
                    view: &t.msaa,
                    depth_slice: None,
                    resolve_target: Some(&t.resolved),
                    ops: g::Operations {
                        load: g::LoadOp::Clear(g::Color { r: clear[0], g: clear[1], b: clear[2], a: 1.0 }),
                        store: g::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(g::RenderPassDepthStencilAttachment {
                    view: &t.depth,
                    depth_ops: Some(g::Operations { load: g::LoadOp::Clear(1.0), store: g::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&gpu.scene);
            pass.set_bind_group(0, &gpu.scene_group, &[]);
            for b in [gpu.fixed.as_ref(), gpu.live.as_ref()].into_iter().flatten() {
                if b.len == 0 {
                    continue;
                }
                pass.set_vertex_buffer(0, b.buf.slice(..b.len as u64 * STRIDE));
                pass.draw(0..b.len as u32, 0..1);
            }
        }
        let clear_ui = f.rt.clear_color();
        f.prepare_ui();
        let mut seen = None;
        f.ui.draw_with(f.encoder, f.target, clear_ui, &mut |pass, site| {
            if site.mark != slot {
                return;
            }
            let [x, y, w, h] = site.instance.rect;
            seen = Some([w.round().max(1.0) as u32, h.round().max(1.0) as u32]);
            let pipeline = gpu.blit_for(device, site.format, !site.srgb_blend) as *const g::RenderPipeline;
            // SAFETY: the pipeline lives in gpu.blit, which is not touched again in this hook call.
            #[allow(unsafe_code)]
            pass.set_pipeline(unsafe { &*pipeline });
            pass.set_bind_group(0, &gpu.targets.as_ref().unwrap().group, &[]);
            pass.set_viewport(x - site.origin[0], y - site.origin[1], w, h, 0.0, 1.0);
            pass.draw(0..3, 0..1);
        });
        if seen.is_some() && seen != self.slot_px {
            self.slot_px = seen;
            self.resized = true;
        }
    }

    pub fn release_gpu(&mut self) {
        self.gpu = None;
    }
}
