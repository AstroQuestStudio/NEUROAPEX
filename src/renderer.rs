use crate::sim::{CarInstance, SegmentInstance};
use crate::track::{SdfCell, SDF_RES};
use eframe::egui;
use eframe::egui_wgpu;
use eframe::wgpu;
use std::sync::Arc;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CameraUniform {
    pub cam_pos: [f32; 2],
    /// World units visible per pixel = 1.0 / zoom (zoom = pixels per world meter)
    pub zoom: f32,
    pub time: f32,
    pub viewport: [f32; 2],
    pub track_length: f32,
    /// 0.0 = Daylight, 1.0 = Twilight, 2.0 = Night GP
    pub lighting_mode: f32,
    pub bounds_min: [f32; 2],
    pub bounds_max: [f32; 2],
    /// Rotation de la vue (rad) : le monde tourne autour du centre de l'écran (caméra poursuite).
    pub rot: f32,
    /// Ligne de départ : position (x, y) et cap (rad) pour tracer grille et stands sans dépendre de la
    /// résolution de la texture de progression.
    pub start: [f32; 3],
    /// 1.0 si la piste a un pont (croisement à deux niveaux) : le tablier est alors dessiné par-dessus, avec son ombre.
    pub bridge: f32,
    pub _pad: f32,
}

/// Persistent GPU resources stored in `egui_wgpu::CallbackResources`.
pub struct GpuRenderer {
    uniform_buf: wgpu::Buffer,
    uniform_bind_group: wgpu::BindGroup,

    // SDF Track Texture + Pipeline
    sdf_texture: wgpu::Texture,
    /// Vue pont (voir `Track::sdf_up`) : le tablier est dessiné par une passe à part, après les voitures de sol.
    bridge_texture: wgpu::Texture,
    bridge_pipeline: wgpu::RenderPipeline,
    track_pipeline: wgpu::RenderPipeline,
    track_bind_group: wgpu::BindGroup,
    uploaded_track_version: u64,

    // Segment Pipeline (skidmarks, ghost line, lidar rays, sparks)
    segment_pipeline: wgpu::RenderPipeline,
    segment_buf: wgpu::Buffer,
    segment_capacity: usize,
    segment_count: u32,

    // Instanced F1 Car Pipeline
    car_pipeline: wgpu::RenderPipeline,
    car_buf: wgpu::Buffer,
    car_capacity: usize,
    car_count: u32,
}

impl GpuRenderer {
    pub fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat) -> Self {
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("camera_uniform"),
            size: std::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let uniform_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("uniform_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("uniform_bg"),
            layout: &uniform_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            }],
        });

        // 512x512 Rgba32Float SDF texture (sampled via textureLoad -> works on all GPUs!)
        let sdf_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("track_sdf_tex"),
            size: wgpu::Extent3d {
                width: SDF_RES as u32,
                height: SDF_RES as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let sdf_view = sdf_texture.create_view(&wgpu::TextureViewDescriptor::default());
        // Même format pour la vue pont (jamais lue quand la piste n'a pas de pont : `bridge` vaut 0 dans l'uniform).
        let bridge_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("track_bridge_tex"),
            size: wgpu::Extent3d { width: SDF_RES as u32, height: SDF_RES as u32, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let bridge_view = bridge_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let tex_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let track_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("track_sdf_bgl"),
            entries: &[tex_entry(0), tex_entry(1)],
        });

        let track_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("track_sdf_bg"),
            layout: &track_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&sdf_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&bridge_view) },
            ],
        });

        let alpha_blend = wgpu::BlendState {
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

        // 1. Track Pipeline
        let track_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("track_shader"),
            source: wgpu::ShaderSource::Wgsl(TRACK_WGSL.into()),
        });
        let track_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("track_pipeline_layout"),
            bind_group_layouts: &[&uniform_bgl, &track_bgl],
            push_constant_ranges: &[],
        });
        let track_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("track_pipeline"),
            layout: Some(&track_layout),
            vertex: wgpu::VertexState {
                module: &track_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &track_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        // 1 bis. Tablier du pont : même shader, point d'entrée `fs_bridge`, dessiné après les voitures de sol.
        let bridge_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("bridge_pipeline"),
            layout: Some(&track_layout),
            vertex: wgpu::VertexState {
                module: &track_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &track_shader,
                entry_point: Some("fs_bridge"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(alpha_blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        // 2. Segment Pipeline
        let seg_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("segment_shader"),
            source: wgpu::ShaderSource::Wgsl(SEGMENT_WGSL.into()),
        });
        let seg_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("segment_pipeline_layout"),
            bind_group_layouts: &[&uniform_bgl],
            push_constant_ranges: &[],
        });
        let seg_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<SegmentInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: 8,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: 16,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32,
                },
                wgpu::VertexAttribute {
                    offset: 24,
                    shader_location: 3,
                    format: wgpu::VertexFormat::Float32x4,
                },
            ],
        };
        let segment_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("segment_pipeline"),
            layout: Some(&seg_layout),
            vertex: wgpu::VertexState {
                module: &seg_shader,
                entry_point: Some("vs_main"),
                buffers: &[seg_vertex_layout],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &seg_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(alpha_blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let segment_capacity = 1024;
        let segment_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("segment_instances"),
            size: (segment_capacity * std::mem::size_of::<SegmentInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // 3. Instanced F1 Car Pipeline
        let car_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("car_shader"),
            source: wgpu::ShaderSource::Wgsl(CAR_WGSL.into()),
        });
        let car_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("car_pipeline_layout"),
            bind_group_layouts: &[&uniform_bgl],
            push_constant_ranges: &[],
        });
        let car_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<CarInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: 8,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32,
                },
                wgpu::VertexAttribute {
                    offset: 12,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32,
                },
                wgpu::VertexAttribute {
                    offset: 16,
                    shader_location: 3,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    offset: 32,
                    shader_location: 4,
                    format: wgpu::VertexFormat::Float32x4,
                },
            ],
        };
        let car_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("car_pipeline"),
            layout: Some(&car_layout),
            vertex: wgpu::VertexState {
                module: &car_shader,
                entry_point: Some("vs_main"),
                buffers: &[car_vertex_layout],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &car_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(alpha_blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let car_capacity = 1024;
        let car_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("car_instances"),
            size: (car_capacity * std::mem::size_of::<CarInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            uniform_buf,
            uniform_bind_group,
            sdf_texture,
            bridge_texture,
            bridge_pipeline,
            track_pipeline,
            track_bind_group,
            uploaded_track_version: 0,
            segment_pipeline,
            segment_buf,
            segment_capacity,
            segment_count: 0,
            car_pipeline,
            car_buf,
            car_capacity,
            car_count: 0,
        }
    }
}

/// Per-frame paint callback passed to `egui::Painter::add`.
pub struct ViewportCallback {
    pub uniform: CameraUniform,
    pub track_version: u64,
    pub sdf_data: Option<Arc<Vec<SdfCell>>>,
    /// Vue pont de la piste (`Track::sdf_up`), `None` sans croisement.
    pub bridge_data: Option<Arc<Vec<SdfCell>>>,
    pub segments: Vec<SegmentInstance>,
    /// Voitures triées : celles de niveau 0 (sol) d'abord, puis celles du pont.
    pub cars: Vec<CarInstance>,
    /// Nombre de voitures de sol au début de `cars` : elles passent SOUS le tablier, les autres au-dessus.
    pub ground_cars: u32,
}

impl egui_wgpu::CallbackTrait for ViewportCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen_descriptor: &egui_wgpu::ScreenDescriptor,
        _egui_encoder: &mut wgpu::CommandEncoder,
        callback_resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(r) = callback_resources.get_mut::<GpuRenderer>() else {
            return Vec::new();
        };

        queue.write_buffer(&r.uniform_buf, 0, bytemuck::bytes_of(&self.uniform));

        // Upload SDF texture only when track changes!
        if r.uploaded_track_version != self.track_version
            && let Some(sdf) = &self.sdf_data {
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &r.sdf_texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    bytemuck::cast_slice(sdf.as_slice()),
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some((SDF_RES * std::mem::size_of::<SdfCell>()) as u32),
                        rows_per_image: Some(SDF_RES as u32),
                    },
                    wgpu::Extent3d {
                        width: SDF_RES as u32,
                        height: SDF_RES as u32,
                        depth_or_array_layers: 1,
                    },
                );
                if let Some(up) = &self.bridge_data {
                    queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &r.bridge_texture,
                            mip_level: 0,
                            origin: wgpu::Origin3d::ZERO,
                            aspect: wgpu::TextureAspect::All,
                        },
                        bytemuck::cast_slice(up.as_slice()),
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some((SDF_RES * std::mem::size_of::<SdfCell>()) as u32),
                            rows_per_image: Some(SDF_RES as u32),
                        },
                        wgpu::Extent3d { width: SDF_RES as u32, height: SDF_RES as u32, depth_or_array_layers: 1 },
                    );
                }
                r.uploaded_track_version = self.track_version;
            }

        // Upload segment instances (grow buffer if needed)
        r.segment_count = self.segments.len() as u32;
        if !self.segments.is_empty() {
            if self.segments.len() > r.segment_capacity {
                r.segment_capacity = self.segments.len().next_power_of_two();
                r.segment_buf = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("segment_instances"),
                    size: (r.segment_capacity * std::mem::size_of::<SegmentInstance>()) as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
            }
            queue.write_buffer(&r.segment_buf, 0, bytemuck::cast_slice(&self.segments));
        }

        // Upload car instances (grow buffer if needed)
        r.car_count = self.cars.len() as u32;
        if !self.cars.is_empty() {
            if self.cars.len() > r.car_capacity {
                r.car_capacity = self.cars.len().next_power_of_two();
                r.car_buf = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("car_instances"),
                    size: (r.car_capacity * std::mem::size_of::<CarInstance>()) as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
            }
            queue.write_buffer(&r.car_buf, 0, bytemuck::cast_slice(&self.cars));
        }

        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        callback_resources: &egui_wgpu::CallbackResources,
    ) {
        let Some(r) = callback_resources.get::<GpuRenderer>() else {
            return;
        };

        // Pass 1: Procedural SDF Motorsport Track
        render_pass.set_pipeline(&r.track_pipeline);
        render_pass.set_bind_group(0, &r.uniform_bind_group, &[]);
        render_pass.set_bind_group(1, &r.track_bind_group, &[]);
        render_pass.draw(0..3, 0..1);

        // Pass 2: Skidmarks, Ghost Racing Line, Lidar Lasers & Sparks
        if r.segment_count > 0 {
            render_pass.set_pipeline(&r.segment_pipeline);
            render_pass.set_bind_group(0, &r.uniform_bind_group, &[]);
            render_pass.set_vertex_buffer(0, r.segment_buf.slice(..));
            render_pass.draw(0..6, 0..r.segment_count);
        }

        // Pass 3: Instanced Anti-Aliased F1/GT Cars. Avec un pont : voitures de sol, tablier par-dessus, voitures du pont.
        let bridge_on = self.uniform.bridge > 0.5;
        let ground = if bridge_on { self.ground_cars.min(r.car_count) } else { r.car_count };
        if ground > 0 {
            render_pass.set_pipeline(&r.car_pipeline);
            render_pass.set_bind_group(0, &r.uniform_bind_group, &[]);
            render_pass.set_vertex_buffer(0, r.car_buf.slice(..));
            render_pass.draw(0..6, 0..ground);
        }
        if bridge_on {
            render_pass.set_pipeline(&r.bridge_pipeline);
            render_pass.set_bind_group(0, &r.uniform_bind_group, &[]);
            render_pass.set_bind_group(1, &r.track_bind_group, &[]);
            render_pass.draw(0..3, 0..1);
            if r.car_count > ground {
                render_pass.set_pipeline(&r.car_pipeline);
                render_pass.set_bind_group(0, &r.uniform_bind_group, &[]);
                render_pass.set_vertex_buffer(0, r.car_buf.slice(..));
                render_pass.draw(0..6, ground..r.car_count);
            }
        }
    }
}

// ============================================================================
// WGSL SHADER 1: PROCEDURAL SDF MOTORSPORT TRACK
// ============================================================================
const TRACK_WGSL: &str = r#"
struct Camera {
    cam_pos: vec2<f32>,
    zoom: f32,
    time: f32,
    viewport: vec2<f32>,
    track_length: f32,
    lighting_mode: f32,
    bounds_min: vec2<f32>,
    bounds_max: vec2<f32>,
    rot: f32,
    start_x: f32,
    start_y: f32,
    start_ang: f32,
    bridge: f32,
};

fn to_ndc(world: vec2<f32>) -> vec2<f32> {
    let d = (world - cam.cam_pos) * cam.zoom;
    let c = cos(cam.rot);
    let s = sin(cam.rot);
    return vec2<f32>(d.x * c - d.y * s, d.x * s + d.y * c) / (cam.viewport * 0.5);
}

@group(0) @binding(0) var<uniform> cam: Camera;
@group(1) @binding(0) var sdf_tex: texture_2d<f32>;
@group(1) @binding(1) var bridge_tex: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    var out: VsOut;
    let p = positions[vid];
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.ndc = p;
    return out;
}

fn hash21(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(123.34, 456.21));
    let r = q + dot(q, q + 45.32);
    return fract(r.x * r.y);
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn sample_sdf(world_pos: vec2<f32>) -> vec4<f32> {
    let uv = (world_pos - cam.bounds_min) / (cam.bounds_max - cam.bounds_min);
    if (uv.x < 0.0 || uv.y < 0.0 || uv.x >= 1.0 || uv.y >= 1.0) {
        return vec4<f32>(100.0, 20.0, 0.0, 0.0);
    }
    let dims = vec2<f32>(textureDimensions(sdf_tex)) - vec2<f32>(1.0);
    let f = uv * dims;
    let i0 = vec2<i32>(floor(f));
    let i1 = min(i0 + vec2<i32>(1, 1), vec2<i32>(dims));
    let frac = fract(f);

    let c00 = textureLoad(sdf_tex, i0, 0);
    let c10 = textureLoad(sdf_tex, vec2<i32>(i1.x, i0.y), 0);
    let c01 = textureLoad(sdf_tex, vec2<i32>(i0.x, i1.y), 0);
    let c11 = textureLoad(sdf_tex, i1, 0);

    // Bilinear for smooth signed distance & half_width
    let sd = mix(mix(c00.x, c10.x, frac.x), mix(c01.x, c11.x, frac.x), frac.y);
    let hw = mix(mix(c00.y, c10.y, frac.x), mix(c01.y, c11.y, frac.x), frac.y);
    let curv = mix(mix(c00.w, c10.w, frac.x), mix(c01.w, c11.w, frac.x), frac.y);

    // Nearest for progress & packed surface+curvature (no interpolation seam between surfaces!)
    let nx = select(i0.x, i1.x, frac.x > 0.5);
    let ny = select(i0.y, i1.y, frac.y > 0.5);
    let near_tex = textureLoad(sdf_tex, vec2<i32>(nx, ny), 0);
    let prog = near_tex.z;
    let packed = near_tex.w;

    return vec4<f32>(sd, hw, prog, packed);
}

// Vue pont : (distance signée, demi-largeur, progression, surface). La demi-largeur est positive là où le segment le plus
// proche est un tablier (pont au-dessus d'une route), négative ailleurs : seul le tablier est dessiné par `fs_bridge`.
fn sample_bridge(world_pos: vec2<f32>) -> vec4<f32> {
    let uv = (world_pos - cam.bounds_min) / (cam.bounds_max - cam.bounds_min);
    if (uv.x < 0.0 || uv.y < 0.0 || uv.x >= 1.0 || uv.y >= 1.0) {
        return vec4<f32>(100.0, -20.0, 0.0, 0.0);
    }
    let dims = vec2<f32>(textureDimensions(bridge_tex)) - vec2<f32>(1.0);
    let f = uv * dims;
    let i0 = vec2<i32>(floor(f));
    let i1 = min(i0 + vec2<i32>(1, 1), vec2<i32>(dims));
    let frac = fract(f);
    let c00 = textureLoad(bridge_tex, i0, 0);
    let c10 = textureLoad(bridge_tex, vec2<i32>(i1.x, i0.y), 0);
    let c01 = textureLoad(bridge_tex, vec2<i32>(i0.x, i1.y), 0);
    let c11 = textureLoad(bridge_tex, i1, 0);
    let sd = mix(mix(c00.x, c10.x, frac.x), mix(c01.x, c11.x, frac.x), frac.y);
    // Demi-largeur signée interpolée : la limite du tablier (+hw / -hw) passe en douceur, sans carrés de texel.
    let hw = mix(mix(c00.y, c10.y, frac.x), mix(c01.y, c11.y, frac.x), frac.y);
    let nx = select(i0.x, i1.x, frac.x > 0.5);
    let ny = select(i0.y, i1.y, frac.y > 0.5);
    let near_tex = textureLoad(bridge_tex, vec2<i32>(nx, ny), 0);
    return vec4<f32>(sd, hw, near_tex.z, near_tex.w);
}

// Couverture du tablier au point donné (0 à 1, adoucie sur un pixel).
fn deck_cover(world_pos: vec2<f32>, px: f32) -> f32 {
    let b = sample_bridge(world_pos);
    return (1.0 - smoothstep(-px * 1.2, px * 1.2, b.x)) * smoothstep(-6.0, 6.0, b.y);
}

// Ombre portée du tablier sur ce qui passe dessous : le pont est plus haut que le sol, son ombre est décalée vers le
// haut-gauche comme celle des arbres. Facteur multiplicatif (1 = pas d'ombre).
fn bridge_shade(world_pos: vec2<f32>, px: f32) -> f32 {
    if (cam.bridge < 0.5) {
        return 1.0;
    }
    let shadow = deck_cover(world_pos + vec2<f32>(-7.0, 7.0), px);
    let covered = deck_cover(world_pos, px);
    return 1.0 - 0.5 * shadow * (1.0 - covered);
}

fn world_of(ndc: vec2<f32>) -> vec2<f32> {
    let screen_offset = ndc * (cam.viewport * 0.5);
    let cr = cos(-cam.rot);
    let sr = sin(-cam.rot);
    let unrot = vec2<f32>(screen_offset.x * cr - screen_offset.y * sr, screen_offset.x * sr + screen_offset.y * cr);
    return cam.cam_pos + unrot / cam.zoom;
}

// Tablier du pont, dessiné APRÈS les voitures de sol : béton, parapets, ombre intérieure, joints de dilatation.
@fragment
fn fs_bridge(in: VsOut) -> @location(0) vec4<f32> {
    let world_pos = world_of(in.ndc);
    let px = 1.0 / max(cam.zoom, 0.001);
    let b = sample_bridge(world_pos);
    let cover = (1.0 - smoothstep(-px * 1.2, px * 1.2, b.x)) * smoothstep(-6.0, 6.0, b.y);
    if (cover < 0.002) {
        discard;
    }
    let lmode = i32(floor(cam.lighting_mode + 0.001));
    let light = select(select(1.0, 0.72, lmode == 1), 0.50, lmode == 2);
    let arc_m = b.z * cam.track_length;
    let edge_d = -b.x; // distance au bord du tablier, positive vers l'intérieur
    let grain = (hash21(floor(world_pos * 2.0)) - 0.5) * 0.02;
    var col = (vec3<f32>(0.205, 0.212, 0.238) + grain) * light;
    // Joints de dilatation en travers de la chaussée.
    let joint = 1.0 - smoothstep(0.0, 0.5, abs(fract(arc_m / 16.0) - 0.5) * 16.0 - 7.4);
    col = mix(col, col * 0.62, joint * 0.7);
    // Ligne centrale pointillée.
    let lat = abs(b.x + abs(b.y));
    let dash = step(0.5, fract(arc_m / 14.0));
    col = mix(col, vec3<f32>(0.62, 0.64, 0.70) * light, (1.0 - smoothstep(0.0, max(0.3, px), lat - 0.35)) * dash * 0.5);
    // Ombre intérieure puis parapet clair en bord de tablier.
    let inner_sh = smoothstep(4.2, 2.4, edge_d) * smoothstep(0.0, 1.0, edge_d);
    col = mix(col, col * 0.55, inner_sh * 0.8);
    let rail = 1.0 - smoothstep(1.6, 2.2, edge_d);
    col = mix(col, vec3<f32>(0.70, 0.68, 0.64) * light, rail);
    let rail_top = 1.0 - smoothstep(0.0, 0.5, abs(edge_d - 1.0));
    col = mix(col, vec3<f32>(0.90, 0.88, 0.82) * light, rail_top * 0.55);
    return vec4<f32>(col, cover);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    // Convert NDC to world coordinates (Y-up in world)
    let screen_offset = in.ndc * (cam.viewport * 0.5);
    let cr = cos(-cam.rot);
    let sr = sin(-cam.rot);
    let unrot = vec2<f32>(screen_offset.x * cr - screen_offset.y * sr, screen_offset.x * sr + screen_offset.y * cr);
    let world_pos = cam.cam_pos + unrot / cam.zoom;
    let px = 1.0 / max(cam.zoom, 0.001);
    // Abscisse le long de la ligne droite de départ, exacte (voir la grille, les stands et les tribunes).
    let along = dot(world_pos - vec2<f32>(cam.start_x, cam.start_y), vec2<f32>(cos(cam.start_ang), sin(cam.start_ang)));

    let data = sample_sdf(world_pos);
    let sd = data.x;
    let hw = data.y;
    let prog = data.z;
    let surf_id = i32(floor(data.w + 0.001));
    let curv = fract(data.w);

    // 1. Background: Day / Twilight / Night GP motorsport paddock + Dynamic Weather Rain!
    let lmode = i32(floor(cam.lighting_mode + 0.001));
    let wetness = clamp(fract(cam.lighting_mode) * 2.0, 0.0, 1.0);
    var bg_base = vec3<f32>(0.062, 0.057, 0.052); // Twilight default
    if (lmode == 0) {
        bg_base = vec3<f32>(0.11, 0.16, 0.12); // Daylight lush motorsport grass
    } else if (lmode == 2) {
        bg_base = vec3<f32>(0.026, 0.024, 0.023); // Night GP deep midnight
    }
    // Darken sky/ground slightly during rain storms
    bg_base = mix(bg_base, bg_base * 0.65 + vec3<f32>(0.01, 0.02, 0.04), wetness * 0.7);
    var col = bg_base;

    // 2.5D Directional Elevation Shadow offset (+3.5m, -3.5m)
    let shadow_sd = sample_sdf(world_pos + vec2<f32>(-3.8, 3.8)).x;
    if (sd > 0.0 && shadow_sd < 0.0) {
        col *= 0.62;
    }

    // Relief du terrain : grandes ondulations + grain fin, éclairés depuis le bas-droit.
    if (sd > 4.0) {
        let terr = vnoise(world_pos * 0.035) * 0.62 + vnoise(world_pos * 0.11) * 0.28 + vnoise(world_pos * 0.5) * 0.10;
        let tgrad = vnoise(world_pos * 0.035 + vec2<f32>(0.9, -0.9)) - vnoise(world_pos * 0.035 - vec2<f32>(0.9, -0.9));
        let ter_tint = select(vec3<f32>(0.9, 1.0, 0.95), vec3<f32>(0.80, 1.0, 0.86), lmode == 0);
        col *= (0.86 + 0.28 * terr + 0.30 * tgrad) * mix(vec3<f32>(1.0), ter_tint, 0.5);
    }

    // Arbres et buissons vus de dessus avec ombre portée (cohérente avec l'ombre de la piste).
    if (sd > 13.0) {
        let fade = smoothstep(13.0, 20.0, sd);
        let cs = 18.0;
        let base_cell = floor(world_pos / cs);
        var canopy = 0.0;
        var tree_shade = 0.0;
        var tree_kind = 0.0;
        var shadow_acc = 0.0;
        for (var j = -1; j <= 1; j = j + 1) {
            for (var i = -1; i <= 1; i = i + 1) {
                let cell = base_cell + vec2<f32>(f32(i), f32(j));
                if (hash21(cell + vec2<f32>(7.1, 3.3)) > 0.40) {
                    let jx = (hash21(cell + vec2<f32>(1.7, 9.2)) - 0.5) * 4.0;
                    let jy = (hash21(cell + vec2<f32>(5.3, 2.8)) - 0.5) * 4.0;
                    let c = (cell + vec2<f32>(0.5)) * cs + vec2<f32>(jx, jy);
                    let kind = hash21(cell + vec2<f32>(11.0, 4.0));
                    let r = 2.2 + 4.2 * kind;
                    let d = length(world_pos - c);
                    let sh = length(world_pos - (c + vec2<f32>(-3.4, 3.4) * (0.6 + kind)));
                    shadow_acc = max(shadow_acc, 1.0 - smoothstep(r * 0.78, r * 1.12, sh));
                    let cov = 1.0 - smoothstep(r * 0.88, r, d);
                    if (cov > canopy) {
                        canopy = cov;
                        let rel = (world_pos - c) / r;
                        tree_shade = clamp(0.64 + 0.42 * dot(rel, vec2<f32>(0.707, -0.707)) - 0.22 * dot(rel, rel), 0.0, 1.0);
                        tree_kind = kind;
                    }
                }
            }
        }
        col *= 1.0 - shadow_acc * fade * (1.0 - canopy) * 0.5;
        var leaf_dark = vec3<f32>(0.012, 0.034, 0.034);
        var leaf_lite = vec3<f32>(0.045, 0.100, 0.080);
        if (lmode == 0) {
            leaf_dark = vec3<f32>(0.045, 0.13, 0.05);
            leaf_lite = vec3<f32>(0.20, 0.42, 0.16);
        } else if (lmode == 1) {
            leaf_dark = vec3<f32>(0.026, 0.070, 0.055);
            leaf_lite = vec3<f32>(0.090, 0.200, 0.120);
        }
        // Les gros arbres sont plus sombres et plus denses, les petits buissons plus clairs.
        let leaf = mix(leaf_dark, leaf_lite, tree_shade) * (1.0 + 0.25 * (0.5 - tree_kind));
        col = mix(col, leaf, canopy * fade);
    }

    let g25 = abs(fract(world_pos / 25.0 + 0.5) - 0.5) * 25.0;
    let line25 = 1.0 - smoothstep(0.0, px * 1.4, min(g25.x, g25.y));
    let g100 = abs(fract(world_pos / 100.0 + 0.5) - 0.5) * 100.0;
    let line100 = 1.0 - smoothstep(0.0, px * 1.6, min(g100.x, g100.y));
    let grid_tint = select(vec3<f32>(0.022, 0.034, 0.054), vec3<f32>(0.025, 0.045, 0.025), lmode == 0);
    let grid_fade = 1.0 - smoothstep(14.0, 34.0, sd);
    col += grid_tint * line25 * 0.45 * grid_fade;
    col += grid_tint * 1.8 * line100 * 0.65 * grid_fade;

    // Night GP Grandstand Camera Flashes twinkling around the outer track perimeter!
    if (lmode == 2 && sd > 12.0 && sd < 26.0) {
        let cell_id = floor(world_pos / 7.5);
        let h = hash21(cell_id + floor(cam.time * 4.0) * 0.13);
        if (h > 0.992) {
            let local_f = fract(world_pos / 7.5) - vec2<f32>(0.5);
            let flash = exp(-dot(local_f, local_f) * 28.0);
            col += vec3<f32>(1.0, 0.96, 0.88) * flash * 0.85;
        }
    }

    // Les tribunes sont à 25-49 m de la piste : elles doivent être dessinées AVANT la sortie rapide des pixels lointains.
    // Tribunes de chaque côté de la ligne droite des stands : gradins en rangées, spectateurs colorés, toit éclairé.
    // Dessinées avec la position exacte de la ligne de départ (comme la grille), donc nettes.
    // Distance latérale exacte à l'axe de la ligne droite (le SDF 512² est trop grossier et s'arrête à ~25 m de la
    // piste). La demi-largeur est lue au point de départ lui-même, là où la texture est exacte.
    var lat_out = 0.0;
    if (abs(along) < 85.0 && sd > 18.0) {
        let hw0 = sample_sdf(vec2<f32>(cam.start_x, cam.start_y)).y;
        lat_out = abs(dot(world_pos - vec2<f32>(cam.start_x, cam.start_y), vec2<f32>(-sin(cam.start_ang), cos(cam.start_ang)))) - hw0;
    }
    if (lat_out > 25.0 && lat_out < 49.0) {
        let u = lat_out - 25.0;
        let row = floor(u / 1.5);
        let slot = floor(along / 1.1);
        let h = hash21(vec2<f32>(slot, row));
        // Secteurs de 18 m, chacun d'une couleur d'écurie : lisible de loin, pas un confetti.
        let sec = hash21(vec2<f32>(floor(along / 18.0), 7.0));
        var crowd = vec3<f32>(0.80, 0.30, 0.22);
        if (sec > 0.25) { crowd = vec3<f32>(0.86, 0.70, 0.28); }
        if (sec > 0.50) { crowd = vec3<f32>(0.30, 0.48, 0.74); }
        if (sec > 0.75) { crowd = vec3<f32>(0.78, 0.78, 0.74); }
        var seat = vec3<f32>(0.13, 0.13, 0.14);
        if (h > 0.18) {
            seat = crowd * (0.50 + 0.40 * h);
        }
        let tread = 0.72 + 0.28 * step(0.35, fract(u / 1.5));
        let depth_shade = mix(1.0, 0.62, u / 23.0);
        let light = select(select(1.0, 0.66, lmode == 1), 0.42, lmode == 2);
        let inside_stand = smoothstep(0.0, 0.5, u) * (1.0 - smoothstep(22.4, 23.0, u)) * smoothstep(85.0, 74.0, abs(along));
        // Arête de toit : un trait clair au sommet des gradins.
        let roof = 1.0 - smoothstep(0.0, 0.6, abs(u - 22.6));
        var stand_col = seat * tread * depth_shade * light + vec3<f32>(0.55, 0.52, 0.46) * roof * light;
        col = mix(col, stand_col, inside_stand);
        // Ombre portée du toit vers le haut-gauche, comme pour les arbres.
        let shadow_band = smoothstep(23.0, 23.6, u) * (1.0 - smoothstep(26.0, 28.0, u)) * smoothstep(85.0, 74.0, abs(along));
        col *= 1.0 - 0.35 * shadow_band;
    }

    // Fast GPU early-out for far background pixels
    if (sd > 28.0) {
        // 5. Subtle Broadcast Cinema Vignette framing the viewport edges
    let vig = 1.0 - dot(in.ndc * 0.55, in.ndc * 0.55) * 0.22;
    col *= clamp(vig, 0.78, 1.0);
    col *= bridge_shade(world_pos, px);

    return vec4<f32>(col, 1.0);
    }

    let outer_glow = exp(-max(sd, 0.0) * 0.045);
    let glow_str = select(0.55, 0.95, lmode == 2);
    col += vec3<f32>(0.025, 0.085, 0.145) * outer_glow * glow_str;

    // Stadium Floodlight Pools illuminating high-curvature corners in Dusk & Night GP!
    if (lmode >= 1) {
        let arc_m_bg = prog * cam.track_length;
        let pole_dist = abs(fract(arc_m_bg / 55.0) - 0.5) * 55.0;
        let flood = exp(-pole_dist * pole_dist * 0.008) * exp(-max(sd + 4.0, 0.0) * 0.065);
        let flood_str = select(0.10, 0.24, lmode == 2);
        col += vec3<f32>(0.95, 0.90, 0.78) * flood * flood_str;
    }

    // Realistic Gravel Traps outside high-curvature corners!
    let gravel_trap = smoothstep(18.0, 15.5, sd) * smoothstep(0.8, 2.2, sd) * smoothstep(0.24, 0.42, curv);
    if (gravel_trap > 0.01) {
        let gnoise = (hash21(floor(world_pos * 0.7)) - 0.5) * 0.07;
        let gcol = select(vec3<f32>(0.24, 0.20, 0.15), vec3<f32>(0.42, 0.36, 0.27), lmode == 0) + gnoise;
        col = mix(col, gcol, gravel_trap * 0.88);
    }

    // Pit-Lane & Paddock Boxes along the main straight (near progress ≈ 0)
    // Distance le long de la piste à la ligne de départ : calculée avec la position/cap exacts de la
    // ligne (la progression lue dans la texture 512² est trop grossière pour des marquages au sol).
    let coarse_start = min(prog, 1.0 - prog) * cam.track_length;
    let near_start = coarse_start < 70.0;
    let dist_pit = select(coarse_start, abs(along), near_start);
    if (dist_pit < 48.0 && sd > 2.5 && sd < 22.0) {
        let pit_apron = smoothstep(22.0, 19.0, sd) * smoothstep(2.5, 4.0, sd) * smoothstep(48.0, 42.0, dist_pit);
        var pit_col = select(vec3<f32>(0.09, 0.10, 0.13), vec3<f32>(0.18, 0.19, 0.22), lmode == 0);
        // Pit garage bays (alternating roof panels)
        if (sd > 10.0 && sd < 18.5) {
            let bay = step(0.15, fract(dist_pit / 9.0));
            let roof = select(vec3<f32>(0.14, 0.16, 0.21), vec3<f32>(0.32, 0.34, 0.38), lmode == 0);
            pit_col = mix(pit_col, roof, bay * 0.85);
            // Warm pit-lane floodlight strip
            let light_strip = 1.0 - smoothstep(0.0, 1.2, abs(sd - 10.2));
            pit_col += vec3<f32>(1.0, 0.82, 0.45) * light_strip * select(0.45, 0.95, lmode == 2);
        }
        col = mix(col, pit_col, pit_apron * 0.92);
    }

    // Tarmac Runoff Apron + Outer TechPro Safety Barrier Lip
    let runoff = smoothstep(10.5, 8.8, sd) * smoothstep(-0.2, 0.4, sd);
    col = mix(col, select(vec3<f32>(0.072, 0.082, 0.102), vec3<f32>(0.16, 0.17, 0.19), lmode == 0), runoff * 0.72);
    let techpro = 1.0 - smoothstep(0.0, max(0.65, px * 1.3), abs(sd - 9.8));
    let tp_stripe = step(0.5, fract((prog * cam.track_length) / 10.0));
    let tp_col = mix(vec3<f32>(0.72, 0.16, 0.20), vec3<f32>(0.85, 0.88, 0.94), tp_stripe);
    col = mix(col, tp_col, techpro * select(0.32, 0.48, lmode == 0));

    // Soft Ambient Occlusion shadow hugging the outside of the track lip
    let lip_ao = exp(-max(sd, 0.0) * 0.75) * smoothstep(-0.2, 0.5, sd);
    col *= (1.0 - lip_ao * 0.32);

    // 2. Inside Track: Multi-Surface Motorsport Rendering
    let inside = 1.0 - smoothstep(-px * 1.2, px * 1.2, sd);
    if (inside > 0.001) {
        let arc_m = prog * cam.track_length;
        let grain = (hash21(floor(world_pos * 1.6)) - 0.5) * 0.024;
        let fine_grain = (hash21(floor(world_pos * 4.2)) - 0.5) * 0.014;
        let coarse = (hash21(floor(world_pos * 0.55)) - 0.5) * 0.055;
        let dist_from_center = clamp((sd + hw) / max(hw, 1.0), 0.0, 1.0);
        let groove = exp(-dist_from_center * dist_from_center * 3.5);
        // Subtle twin tire-track rubber grooves along the racing line
        let tire_track = exp(-pow(abs(dist_from_center) - 0.22, 2.0) * 38.0);

        // Base dry motorsport asphalt with rubbered-in twin grooves & subtle floodlight sheen
        var surf_col = vec3<f32>(0.142, 0.152, 0.176)
            - vec3<f32>(0.026, 0.026, 0.030) * groove
            - vec3<f32>(0.018, 0.018, 0.020) * tire_track
            + grain + fine_grain;
        if (lmode >= 1) {
            let pole_d = abs(fract(arc_m / 55.0) - 0.5) * 55.0;
            let sheen = exp(-pole_d * pole_d * 0.014) * select(0.035, 0.075, lmode == 2);
            surf_col += vec3<f32>(0.85, 0.90, 1.0) * sheen * (0.65 + 0.35 * tire_track);
        }

        if (surf_id == 1) {
            // Wet / Rain: darker reflective sheen + subtle animated rain shimmer
            let shimmer = sin(world_pos.x * 0.45 + cam.time * 3.0) * cos(world_pos.y * 0.45 - cam.time * 2.5);
            surf_col = vec3<f32>(0.085, 0.118, 0.165) - vec3<f32>(0.02) * groove + vec3<f32>(0.03, 0.06, 0.09) * max(shimmer, 0.0) + grain;
        } else if (surf_id == 2) {
            // Ice: crisp glacial cyan-white with subtle crystalline streaks
            let streak = sin((world_pos.x + world_pos.y) * 0.22) * 0.5 + 0.5;
            surf_col = mix(vec3<f32>(0.46, 0.68, 0.82), vec3<f32>(0.64, 0.84, 0.96), streak * 0.45) + grain * 0.6;
        } else if (surf_id == 3) {
            // Gravel / Dirt: warm textured rally earth
            surf_col = vec3<f32>(0.34, 0.25, 0.17) - vec3<f32>(0.04, 0.03, 0.02) * groove + coarse;
        } else if (surf_id == 4) {
            // DRS Boost Zone: high-grip tarmac with animated glowing forward chevrons!
            let chev_phase = fract((arc_m - cam.time * 42.0) / 16.0 - abs(sd + hw) * 0.022);
            let chev = smoothstep(0.68, 0.82, chev_phase) * (1.0 - smoothstep(0.86, 0.96, chev_phase));
            surf_col = mix(surf_col, vec3<f32>(0.12, 0.88, 0.62), chev * 0.42);
        }

        // Subtle dashed centerline guide
        let center_line = 1.0 - smoothstep(0.0, max(0.35, px * 1.2), abs(sd + hw));
        let dash = step(0.48, fract(arc_m / 18.0));
        surf_col = mix(surf_col, vec3<f32>(0.26, 0.32, 0.42), center_line * dash * 0.30);

        // Sector markers at 25%, 50%, 75%
        let s1 = abs(prog - 0.25) * cam.track_length;
        let s2 = abs(prog - 0.50) * cam.track_length;
        let s3 = abs(prog - 0.75) * cam.track_length;
        let sector_d = min(s1, min(s2, s3));
        let sector_line = 1.0 - smoothstep(0.0, max(0.8, px * 1.5), sector_d);
        surf_col = mix(surf_col, vec3<f32>(0.22, 0.75, 0.95), sector_line * 0.32);

        // Crisp Checkered Start / Finish Line at progress ≈ 0
        let dist_start = dist_pit;
        if (dist_start < 4.5) {
            let lateral = (sd + hw);
            let cx = floor(dist_start / 1.5);
            let cy = floor(lateral / 1.5);
            let checker = fract((cx + cy) * 0.5) * 2.0;
            let sf_col = mix(vec3<f32>(0.08, 0.09, 0.11), vec3<f32>(0.95, 0.97, 1.0), step(0.5, checker));
            let sf_mask = 1.0 - smoothstep(3.8, 4.3, dist_start);
            surf_col = mix(surf_col, sf_col, sf_mask * 0.94);
        }

        // Authentic Painted White F1 Starting Grid Boxes behind Start/Finish line!
        let dist_behind = select(0.0, -along, near_start && prog > 0.5);
        if (dist_behind > 5.5 && dist_behind < 58.0) {
            let lat_norm = abs(sd + hw) / max(hw, 1.0);
            let slot_phase = fract((dist_behind - 5.5) / 10.5);
            let front_bar = (1.0 - smoothstep(0.0, 0.045, abs(slot_phase - 0.12))) * smoothstep(0.55, 0.45, abs(lat_norm - 0.34));
            let side_bar = step(0.12, slot_phase) * step(slot_phase, 0.42) * (1.0 - smoothstep(0.0, 0.035, abs(abs(lat_norm - 0.34) - 0.14)));
            let grid_paint = clamp(front_bar + side_bar, 0.0, 1.0) * smoothstep(58.0, 52.0, dist_behind);
            surf_col = mix(surf_col, vec3<f32>(0.90, 0.93, 0.97), grid_paint * 0.42);
        }

        // Crisp F1 Red & White Kerbs along track edge
        let kerb_width = mix(1.4, 2.6, clamp(curv, 0.0, 1.0));
        let kerb_mask = smoothstep(-kerb_width - px, -kerb_width + px, sd);
        let kerb_stripe = step(0.5, fract(arc_m / 6.5));
        let kerb_primary = select(vec3<f32>(0.90, 0.16, 0.22), vec3<f32>(0.15, 0.85, 0.65), surf_id == 4);
        let kerb_col = mix(kerb_primary, vec3<f32>(0.95, 0.96, 0.98), kerb_stripe);
        surf_col = mix(surf_col, kerb_col, kerb_mask * 0.92);

        col = mix(col, surf_col, inside);
    }

    // 3. Precision barrier wall line
    let wall_line = 1.0 - smoothstep(0.0, max(0.75, px * 1.6), abs(sd - 0.35));
    var wall_col = mix(vec3<f32>(0.93, 0.89, 0.79), vec3<f32>(0.98, 0.42, 0.18), clamp(curv, 0.0, 1.0));
    if (surf_id == 2) {
        wall_col = vec3<f32>(0.74, 0.84, 0.92);
    } else if (surf_id == 4) {
        wall_col = vec3<f32>(0.42, 0.86, 0.58);
    }
    // Mur en relief : sommet éclairé et face intérieure ombrée selon l'orientation du mur.
    if (sd > -0.5 && sd < 2.4) {
        let e = 0.9;
        let gx = sample_sdf(world_pos + vec2<f32>(e, 0.0)).x - sample_sdf(world_pos - vec2<f32>(e, 0.0)).x;
        let gy = sample_sdf(world_pos + vec2<f32>(0.0, e)).x - sample_sdf(world_pos - vec2<f32>(0.0, e)).x;
        let n = normalize(vec2<f32>(gx, gy) + vec2<f32>(1e-5));
        let facing = dot(n, vec2<f32>(0.707, -0.707));
        let band = smoothstep(-0.1, 0.5, sd) * (1.0 - smoothstep(1.2, 2.3, sd));
        col = mix(col, col * (0.62 + 0.55 * (facing * 0.5 + 0.5)) + vec3<f32>(0.03) * max(facing, 0.0), band * 0.8);
    }
    col = mix(col, wall_col, wall_line * 0.88);

    // 4. Dynamic Weather Falling Rain Streaks & Wet Sheen!
    if (wetness > 0.08) {
        let rain_uv = world_pos * 0.18 + vec2<f32>(cam.time * 4.5, cam.time * 16.0);
        let rcell = floor(rain_uv);
        let rfrac = fract(rain_uv);
        let rh = hash21(rcell);
        if (rh > 0.88 - wetness * 0.15) {
            let streak = (1.0 - smoothstep(0.0, 0.09, abs(rfrac.x - 0.5))) * smoothstep(0.1, 0.8, rfrac.y);
            col += vec3<f32>(0.45, 0.68, 0.92) * streak * wetness * 0.45;
        }
        if (inside > 0.1) {
            col = mix(col, col * 0.80 + vec3<f32>(0.03, 0.07, 0.12), wetness * 0.45);
        }
    }

    // 5. Subtle Broadcast Cinema Vignette framing the viewport edges
    let vig = 1.0 - dot(in.ndc * 0.55, in.ndc * 0.55) * 0.22;
    col *= clamp(vig, 0.78, 1.0);
    col *= bridge_shade(world_pos, px);

    return vec4<f32>(col, 1.0);
}
"#;

// ============================================================================
// WGSL SHADER 2: INSTANCED SEGMENTS (SKIDMARKS, GHOST LINE, LIDAR, SPARKS)
// ============================================================================
const SEGMENT_WGSL: &str = r#"
struct Camera {
    cam_pos: vec2<f32>,
    zoom: f32,
    time: f32,
    viewport: vec2<f32>,
    track_length: f32,
    lighting_mode: f32,
    bounds_min: vec2<f32>,
    bounds_max: vec2<f32>,
    rot: f32,
    _p0: f32,
    _p1: f32,
    _p2: f32,
};

fn to_ndc(world: vec2<f32>) -> vec2<f32> {
    let d = (world - cam.cam_pos) * cam.zoom;
    let c = cos(cam.rot);
    let s = sin(cam.rot);
    return vec2<f32>(d.x * c - d.y * s, d.x * s + d.y * c) / (cam.viewport * 0.5);
}

@group(0) @binding(0) var<uniform> cam: Camera;

struct SegIn {
    @location(0) a: vec2<f32>,
    @location(1) b: vec2<f32>,
    @location(2) width: f32,
    @location(3) color: vec4<f32>,
};

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, inst: SegIn) -> VsOut {
    var quad = array<vec2<f32>, 6>(
        vec2<f32>(0.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0,  1.0),
        vec2<f32>(0.0, -1.0),
        vec2<f32>(1.0,  1.0),
        vec2<f32>(0.0,  1.0),
    );
    let q = quad[vid];
    let dir = inst.b - inst.a;
    let len = max(length(dir), 0.001);
    let fwd = dir / len;
    let right = vec2<f32>(-fwd.y, fwd.x);
    let half_w = max(inst.width, 0.8 / max(cam.zoom, 0.01));

    let world = inst.a + fwd * (q.x * len) + right * (q.y * half_w);
    let ndc = to_ndc(world);

    var out: VsOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.color = inst.color;
    out.uv = q;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let edge = 1.0 - smoothstep(0.55, 1.0, abs(in.uv.y));
    return vec4<f32>(in.color.rgb, in.color.a * edge);
}
"#;

// ============================================================================
// WGSL SHADER 3: INSTANCED ANTI-ALIASED F1 / GT RACE CARS
// ============================================================================
const CAR_WGSL: &str = r#"
struct Camera {
    cam_pos: vec2<f32>,
    zoom: f32,
    time: f32,
    viewport: vec2<f32>,
    track_length: f32,
    lighting_mode: f32,
    bounds_min: vec2<f32>,
    bounds_max: vec2<f32>,
    rot: f32,
    _p0: f32,
    _p1: f32,
    _p2: f32,
};

fn to_ndc(world: vec2<f32>) -> vec2<f32> {
    let d = (world - cam.cam_pos) * cam.zoom;
    let c = cos(cam.rot);
    let s = sin(cam.rot);
    return vec2<f32>(d.x * c - d.y * s, d.x * s + d.y * c) / (cam.viewport * 0.5);
}

@group(0) @binding(0) var<uniform> cam: Camera;

struct CarIn {
    @location(0) pos: vec2<f32>,
    @location(1) angle: f32,
    @location(2) speed_norm: f32,
    @location(3) color: vec4<f32>,
    @location(4) flags: vec4<f32>, // x=brake, y=elite_glow, z=alpha, w=steer
};

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) flags: vec4<f32>,
    @location(3) speed_norm: f32,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, inst: CarIn) -> VsOut {
    var quad = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
        vec2<f32>(-1.0,  1.0),
    );
    // Bounding quad in car-local meters (extended forward +X for Night headlight cones!)
    let half_ext = vec2<f32>(8.2, 4.0);
    let local = quad[vid] * half_ext + vec2<f32>(2.4, 0.0);

    let c = cos(inst.angle);
    let s = sin(inst.angle);
    let rot = vec2<f32>(local.x * c - local.y * s, local.x * s + local.y * c);
    let world = inst.pos + rot;
    let ndc = to_ndc(world);

    var out: VsOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.local = local;
    out.color = inst.color;
    out.flags = inst.flags;
    out.speed_norm = inst.speed_norm;
    return out;
}

fn sd_round_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + vec2<f32>(r);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let p = in.local;
    let aa = max(0.08, 1.25 / max(cam.zoom, 0.05));
    let brake = in.flags.x;
    let elite = in.flags.y;
    let master_alpha = in.flags.z;
    let steer = in.flags.w;

    var col = vec3<f32>(0.0);
    var alpha = 0.0;

    // 1. Soft elite/leader neon aura + ground shadow
    let aura_d = length(p * vec2<f32>(0.72, 1.15));
    if (elite > 0.05) {
        let pulse = 0.85 + 0.15 * sin(cam.time * 6.0);
        let glow = exp(-aura_d * 0.65) * elite * 0.55 * pulse;
        col = mix(col, in.color.rgb * 1.25, 1.0);
        alpha = max(alpha, glow);
    }

    // Subtle ground drop shadow
    let shadow_d = sd_round_box(p - vec2<f32>(-0.2, -0.2), vec2<f32>(3.1, 1.45), 0.5);
    let shadow_a = (1.0 - smoothstep(-0.3, 0.8, shadow_d)) * 0.35 * master_alpha;
    if (shadow_a > alpha) {
        col = vec3<f32>(0.01, 0.01, 0.02);
        alpha = shadow_a;
    }

    // 2. Four F1 tires (front wheels visibly rotate with steering!)
    let rear_w = sd_round_box(vec2<f32>(p.x + 1.85, abs(p.y) - 1.38), vec2<f32>(0.72, 0.34), 0.12);
    let f_center = vec2<f32>(1.55, select(-1.32, 1.32, p.y >= 0.0));
    let fp = p - f_center;
    let sc = cos(steer * 0.42);
    let ss = sin(steer * 0.42);
    let fp_rot = vec2<f32>(fp.x * sc + fp.y * ss, -fp.x * ss + fp.y * sc);
    let front_w = sd_round_box(fp_rot, vec2<f32>(0.65, 0.28), 0.10);
    let wheel_d = min(rear_w, front_w);
    // Niveau de détail : en vue d'ensemble (peu de pixels par mètre) les roues, le halo et les prises
    // d'air passent sous le pixel et se réduisent à du bruit ; on fond la voiture en une silhouette pleine.
    let detail = smoothstep(2.2, 5.5, cam.zoom);
    let lod = 1.0 - detail;
    let wheel_m = (1.0 - smoothstep(-aa, aa, wheel_d)) * detail;
    if (wheel_m > 0.01) {
        let tire_col = vec3<f32>(0.08, 0.09, 0.11);
        col = mix(col, tire_col, wheel_m);
        alpha = max(alpha, wheel_m * master_alpha);
    }

    // 3. Aerodynamic F1 Chassis (tapered nose + sidepods + front & rear wings)
    let nose = sd_round_box(p - vec2<f32>(1.45, 0.0), vec2<f32>(1.75, mix(0.36, 0.82, clamp((2.8 - p.x) * 0.35, 0.0, 1.0))), 0.22);
    let sidepods = sd_round_box(p - vec2<f32>(-0.35, 0.0), vec2<f32>(1.85, 1.12), 0.42);
    let front_wing = sd_round_box(p - vec2<f32>(2.95, 0.0), vec2<f32>(0.36, 1.48), 0.12);
    let rear_wing = sd_round_box(p - vec2<f32>(-2.85, 0.0), vec2<f32>(0.42, 1.36), 0.12);
    let body_d = min(min(nose, sidepods), min(front_wing, rear_wing)) - 0.55 * lod;
    let body_m = 1.0 - smoothstep(-aa, aa, body_d);

    if (body_m > 0.01) {
        // Racing livery shading + sculpted sidepod air intakes + metallic gloss
        let highlight = 1.0 - smoothstep(0.0, 1.0, abs(p.y)) * 0.25;
        let nose_grad = clamp((p.x + 3.0) / 6.0, 0.0, 1.0);
        var body_col = in.color.rgb * (0.76 + 0.36 * highlight) * (0.86 + 0.22 * nose_grad);

        // Dark carbon wings & sidepod cooling vents
        let wing_m = 1.0 - smoothstep(-aa, aa, min(front_wing, rear_wing));
        body_col = mix(body_col, body_col * 0.50 + vec3<f32>(0.08), wing_m * 0.72);
        let intake_d = sd_round_box(vec2<f32>(p.x - 0.35, abs(p.y) - 0.78), vec2<f32>(0.36, 0.18), 0.06);
        let intake_m = 1.0 - smoothstep(-aa, aa, intake_d);
        body_col = mix(body_col, vec3<f32>(0.05, 0.06, 0.09), intake_m * 0.85 * detail);

        // Crisp center racing stripe + metallic rim specular
        let stripe = (1.0 - smoothstep(0.0, 0.22, abs(p.y))) * step(-2.2, p.x) * step(p.x, 2.7);
        body_col = mix(body_col, vec3<f32>(0.98, 0.99, 1.0), stripe * 0.32 * detail);

        // Active DRS / ERS glowing rear-wing flap at high speed!
        if (in.speed_norm > 0.86) {
            let drs_flap = 1.0 - smoothstep(-aa, aa, sd_round_box(p - vec2<f32>(-2.92, 0.0), vec2<f32>(0.14, 1.24), 0.04));
            let drs_tint = select(vec3<f32>(0.22, 0.85, 1.0), vec3<f32>(0.16, 0.98, 0.65), in.speed_norm > 0.96);
            body_col = mix(body_col, drs_tint, drs_flap * 0.85);
        }

        col = mix(col, body_col, body_m);
        alpha = max(alpha, body_m * master_alpha);
    }

    // 4. Dark Tinted Cockpit Canopy + F1 Halo Y-Bar
    let cockpit_d = sd_round_box(p - vec2<f32>(-0.25, 0.0), vec2<f32>(0.95, 0.44), 0.34);
    let cockpit_m = (1.0 - smoothstep(-aa, aa, cockpit_d)) * mix(0.55, 1.0, detail);
    if (cockpit_m > 0.01) {
        let glass = vec3<f32>(0.06, 0.10, 0.16) + vec3<f32>(0.15, 0.25, 0.35) * smoothstep(-0.3, 0.5, p.x);
        col = mix(col, glass, cockpit_m);
        alpha = max(alpha, cockpit_m * master_alpha);
    }
    let halo_ring = abs(sd_round_box(p - vec2<f32>(-0.18, 0.0), vec2<f32>(0.72, 0.36), 0.28)) - 0.07;
    let halo_stem = sd_round_box(p - vec2<f32>(0.42, 0.0), vec2<f32>(0.24, 0.06), 0.02);
    let halo_m = (1.0 - smoothstep(-aa, aa, min(halo_ring, halo_stem))) * detail;
    if (halo_m > 0.01) {
        col = mix(col, vec3<f32>(0.14, 0.16, 0.20), halo_m * 0.9);
        alpha = max(alpha, halo_m * master_alpha);
    }

    // 5. Dynamic Headlight Beam Cones (bright in Twilight / Night GP!) & Brake / DRS Lights
    let hl = length(vec2<f32>(p.x - 2.95, abs(p.y) - 0.55));
    let hl_glow = exp(-hl * 2.6) * 0.80 * master_alpha;
    col += vec3<f32>(0.88, 0.95, 1.0) * hl_glow;
    alpha = max(alpha, hl_glow * 0.6);

    // Volumetric headlight cone projecting forward onto asphalt in Twilight (1) & Night GP (2)
    if (p.x > 2.6 && cam.lighting_mode > 0.5) {
        let fwd_d = p.x - 2.6;
        let cone_w = 0.75 + fwd_d * 0.32;
        let lat_fade = 1.0 - smoothstep(cone_w * 0.35, cone_w, abs(p.y));
        let len_fade = exp(-fwd_d * 0.22);
        let night_boost = select(0.24, 0.62, cam.lighting_mode > 1.5);
        let beam = lat_fade * len_fade * night_boost * master_alpha;
        col = mix(col, vec3<f32>(0.92, 0.96, 1.0), beam);
        alpha = max(alpha, beam);
    }

    if (brake > 0.05) {
        let bl = length(vec2<f32>(p.x + 3.05, abs(p.y) - 0.62));
        let bl_glow = exp(-bl * 2.2) * brake * 1.25 * master_alpha;
        col += vec3<f32>(1.0, 0.12, 0.10) * bl_glow;
        alpha = max(alpha, bl_glow * 0.82);
    } else if (in.speed_norm > 0.65) {
        let ex = length(vec2<f32>(p.x + 3.35, p.y * 1.6));
        let ex_glow = exp(-ex * 2.0) * (in.speed_norm - 0.65) * 1.6 * master_alpha;
        let drs_col = select(vec3<f32>(0.25, 0.75, 1.0), vec3<f32>(0.18, 0.98, 0.62), in.speed_norm > 0.98);
        col += drs_col * ex_glow;
        alpha = max(alpha, ex_glow * 0.55);
    }

    if (alpha < 0.005) {
        discard;
    }
    return vec4<f32>(col, clamp(alpha, 0.0, 1.0));
}
"#;
