//! Metal texture uploads and presentation for the native workspace.

use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use wgpu::{CurrentSurfaceTexture, util::DeviceExt};
use winit::window::Window;

use crate::protocol::{Frame, Region};

pub(crate) struct Metal {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    shader: wgpu::ShaderModule,
    layer_layout: wgpu::BindGroupLayout,
    viewport_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

pub(crate) struct Layer {
    bind_group: wgpu::BindGroup,
    texture: wgpu::Texture,
    geometry: wgpu::Buffer,
    position: (i32, i32),
}

pub(crate) struct WindowSurface {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    configuration: wgpu::SurfaceConfiguration,
    configured: bool,
    pipeline: wgpu::RenderPipeline,
    viewport: wgpu::Buffer,
    viewport_group: wgpu::BindGroup,
}

impl Metal {
    pub(crate) fn new() -> Result<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::METAL,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .context("request the Metal adapter")?;
        let info = adapter.get_info();
        ensure!(
            info.backend == wgpu::Backend::Metal,
            "expected a Metal adapter"
        );
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("Subtract workspace"),
            ..Default::default()
        }))
        .context("create the Metal device")?;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Wayland surface shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("metal.wgsl").into()),
        });
        let layer_layout = layer_layout(&device);
        let viewport_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Wayland window logical extent"),
            entries: &[vertex_uniform(0)],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Wayland surface sampling"),
            ..Default::default()
        });

        eprintln!("Metal adapter: {}", info.name);
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            shader,
            layer_layout,
            viewport_layout,
            sampler,
        })
    }

    pub(crate) fn window(&self, window: Arc<Window>) -> Result<WindowSurface> {
        let surface = self
            .instance
            .create_surface(Arc::clone(&window))
            .context("attach Metal to the AppKit window")?;
        let size = window.inner_size();
        let mut configuration = surface
            .get_default_config(&self.adapter, size.width.max(1), size.height.max(1))
            .context("find a Metal format for the AppKit window")?;
        let formats = surface.get_capabilities(&self.adapter).formats;
        if let Some(format) = formats.into_iter().find(wgpu::TextureFormat::is_srgb) {
            configuration.format = format;
        }
        let viewport = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("window logical extent"),
            size: 8,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let viewport_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("window logical extent"),
            layout: &self.viewport_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: viewport.as_entire_binding(),
            }],
        });
        let pipeline = self.pipeline(configuration.format);
        Ok(WindowSurface {
            window,
            surface,
            configuration,
            configured: false,
            pipeline,
            viewport,
            viewport_group,
        })
    }

    pub(crate) fn layer(&self, frame: &Frame) -> Result<Layer> {
        ensure!(
            frame.reset,
            "region update arrived before a complete surface"
        );
        let texture = self.new_texture(frame.width, frame.height)?;
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let geometry = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Wayland surface logical rectangle"),
                contents: geometry_bytes(frame).as_flattened(),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Wayland surface"),
            layout: &self.layer_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: geometry.as_entire_binding(),
                },
            ],
        });
        let layer = Layer {
            bind_group,
            texture,
            geometry,
            position: (frame.x, frame.y),
        };
        layer.write_regions(&self.queue, &frame.regions);
        Ok(layer)
    }

    fn new_texture(&self, width: u32, height: u32) -> Result<wgpu::Texture> {
        let max_dimension = self.device.limits().max_texture_dimension_2d;
        ensure!(
            (1..=max_dimension).contains(&width) && (1..=max_dimension).contains(&height),
            "surface dimensions {width}×{height} exceed Metal texture limits"
        );
        Ok(self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Wayland surface pixels"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        }))
    }

    fn pipeline(&self, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
        let layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Wayland surface pipeline layout"),
                bind_group_layouts: &[Some(&self.layer_layout), Some(&self.viewport_layout)],
                immediate_size: 0,
            });
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Wayland surface pipeline"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &self.shader,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &self.shader,
                    entry_point: Some("fragment"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
    }
}

impl Layer {
    pub(crate) fn fits(&self, frame: &Frame) -> bool {
        self.texture.width() == frame.width && self.texture.height() == frame.height
    }

    pub(crate) fn update(&mut self, metal: &Metal, frame: &Frame) {
        let position = (frame.x, frame.y);
        if self.position != position {
            metal
                .queue
                .write_buffer(&self.geometry, 0, geometry_bytes(frame).as_flattened());
            self.position = position;
        }
        self.write_regions(&metal.queue, &frame.regions);
    }

    fn write_regions(&self, queue: &wgpu::Queue, regions: &[Region]) {
        for region in regions {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    origin: wgpu::Origin3d {
                        x: region.x,
                        y: region.y,
                        z: 0,
                    },
                    ..self.texture.as_image_copy()
                },
                &region.rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(region.width * 4),
                    rows_per_image: Some(region.height),
                },
                wgpu::Extent3d {
                    width: region.width,
                    height: region.height,
                    depth_or_array_layers: 1,
                },
            );
        }
    }
}

fn geometry_bytes(frame: &Frame) -> [[u8; 4]; 4] {
    [
        frame.x as f32,
        frame.y as f32,
        frame.width as f32,
        frame.height as f32,
    ]
    .map(f32::to_ne_bytes)
}

impl WindowSurface {
    pub(crate) fn draw<'a>(
        &mut self,
        metal: &Metal,
        content_size: (u32, u32),
        layers: impl Iterator<Item = &'a Layer>,
    ) -> Result<bool> {
        let size = self.window.inner_size();
        let (width, height) = content_size;
        if size.width == 0 || size.height == 0 || width == 0 || height == 0 {
            return Ok(false);
        }
        self.configure(metal, size.width, size.height);
        let frame = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(frame) => frame,
            CurrentSurfaceTexture::Suboptimal(frame) => {
                self.configured = false;
                self.window.request_redraw();
                frame
            }
            CurrentSurfaceTexture::Outdated => {
                self.configured = false;
                self.window.request_redraw();
                return Ok(false);
            }
            CurrentSurfaceTexture::Lost => {
                *self = metal.window(Arc::clone(&self.window))?;
                self.window.request_redraw();
                return Ok(false);
            }
            CurrentSurfaceTexture::Timeout => {
                self.window.request_redraw();
                return Ok(false);
            }
            CurrentSurfaceTexture::Occluded => return Ok(false),
            CurrentSurfaceTexture::Validation => bail!("Metal drawable validation failed"),
        };
        metal.queue.write_buffer(
            &self.viewport,
            0,
            [width as f32, height as f32]
                .map(f32::to_ne_bytes)
                .as_flattened(),
        );
        self.present(metal, frame, layers);
        Ok(true)
    }

    fn configure(&mut self, metal: &Metal, width: u32, height: u32) {
        if !self.configured
            || self.configuration.width != width
            || self.configuration.height != height
        {
            self.configuration.width = width;
            self.configuration.height = height;
            self.surface.configure(&metal.device, &self.configuration);
            self.configured = true;
        }
    }

    fn present<'a>(
        &self,
        metal: &Metal,
        frame: wgpu::SurfaceTexture,
        layers: impl Iterator<Item = &'a Layer>,
    ) {
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = metal
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("compose Wayland window"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("compose Wayland window"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.93,
                            g: 0.92,
                            b: 0.89,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(1, &self.viewport_group, &[]);
            for layer in layers {
                pass.set_bind_group(0, &layer.bind_group, &[]);
                pass.draw(0..4, 0..1);
            }
        }
        self.window.pre_present_notify();
        metal.queue.submit([encoder.finish()]);
        metal.queue.present(frame);
    }
}

fn layer_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("Wayland surface texture and geometry"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            vertex_uniform(2),
        ],
    })
}

fn vertex_uniform(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}
