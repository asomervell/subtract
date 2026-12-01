//! GPU uploads and presentation for the native workspace.

use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use wgpu::{CurrentSurfaceTexture, util::DeviceExt};
use winit::window::{Theme, Window};

use crate::protocol::{Frame, Region};
use crate::scene::{self, SceneLayer};

#[cfg(target_os = "macos")]
const BACKEND: (wgpu::Backends, wgpu::Backend) = (wgpu::Backends::METAL, wgpu::Backend::Metal);
#[cfg(target_os = "linux")]
const BACKEND: (wgpu::Backends, wgpu::Backend) = (wgpu::Backends::VULKAN, wgpu::Backend::Vulkan);

const PAPER: wgpu::Color = wgpu::Color {
    r: 0.93,
    g: 0.92,
    b: 0.89,
    a: 1.0,
};
// Linear sRGB values for the Stone surface color #1a1a19.
const STONE: wgpu::Color = wgpu::Color {
    r: 0.010_329_823,
    g: 0.010_329_823,
    b: 0.009_721_217,
    a: 1.0,
};

pub(crate) struct Renderer {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    shader: wgpu::ShaderModule,
    scene_shader: wgpu::ShaderModule,
    layer_layout: wgpu::BindGroupLayout,
    viewport_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

pub(crate) struct Layer {
    bind_group: wgpu::BindGroup,
    texture: wgpu::Texture,
    geometry: wgpu::Buffer,
    rectangle: (i32, i32, u32, u32),
}

pub(crate) struct WindowSurface {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    configuration: wgpu::SurfaceConfiguration,
    configured: bool,
    pipeline: wgpu::RenderPipeline,
    scene_pipeline: wgpu::RenderPipeline,
    viewport: wgpu::Buffer,
    viewport_group: wgpu::BindGroup,
    background: wgpu::Color,
}

impl Renderer {
    pub(crate) fn new() -> Result<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: BACKEND.0,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .context("request a native GPU adapter")?;
        let info = adapter.get_info();
        ensure!(
            info.backend == BACKEND.1,
            "expected a {:?} adapter",
            BACKEND.1,
        );
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("Subtract workspace"),
            ..Default::default()
        }))
        .context("create the GPU device")?;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Wayland surface shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("surface.wgsl").into()),
        });
        let scene_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Display-list rectangle shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("scene.wgsl").into()),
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

        eprintln!("{:?} adapter: {}", info.backend, info.name);
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            shader,
            scene_shader,
            layer_layout,
            viewport_layout,
            sampler,
        })
    }

    pub(crate) fn window(&self, window: Arc<Window>) -> Result<WindowSurface> {
        let surface = self
            .instance
            .create_surface(Arc::clone(&window))
            .context("attach the renderer to the native window")?;
        let size = window.inner_size();
        let mut configuration = surface
            .get_default_config(&self.adapter, size.width.max(1), size.height.max(1))
            .context("find a presentation format for the native window")?;
        let capabilities = surface.get_capabilities(&self.adapter);
        if let Some(format) = capabilities
            .formats
            .into_iter()
            .find(wgpu::TextureFormat::is_srgb)
        {
            configuration.format = format;
        }
        #[cfg(target_os = "macos")]
        if let Some(mode) = metal_transparency_mode(&capabilities.alpha_modes) {
            configuration.alpha_mode = mode;
            window.set_transparent(true);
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
        let scene_pipeline = scene::pipeline(
            &self.device,
            &self.scene_shader,
            &self.viewport_layout,
            configuration.format,
        );
        let background = surface_background(window.theme(), configuration.alpha_mode);
        Ok(WindowSurface {
            window,
            surface,
            configuration,
            configured: false,
            pipeline,
            scene_pipeline,
            viewport,
            viewport_group,
            background,
        })
    }

    pub(crate) fn update_scene(&self, layer: &mut SceneLayer, scene: &subtract_scene::Scene) {
        layer.update(&self.device, &self.queue, scene);
    }

    pub(crate) fn layer(&self, frame: &Frame) -> Result<Layer> {
        ensure!(
            frame.reset,
            "region update arrived before a complete surface"
        );
        let (width, height) = frame.raster_size();
        let texture = self.new_texture(width, height)?;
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
            rectangle: (frame.x, frame.y, frame.width, frame.height),
        };
        layer.write_regions(&self.queue, &frame.regions);
        Ok(layer)
    }

    fn new_texture(&self, width: u32, height: u32) -> Result<wgpu::Texture> {
        let max_dimension = self.device.limits().max_texture_dimension_2d;
        ensure!(
            (1..=max_dimension).contains(&width) && (1..=max_dimension).contains(&height),
            "surface dimensions {width}×{height} exceed GPU texture limits"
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
        (self.texture.width(), self.texture.height()) == frame.raster_size()
    }

    pub(crate) fn update(&mut self, renderer: &Renderer, frame: &Frame) {
        let rectangle = (frame.x, frame.y, frame.width, frame.height);
        if self.rectangle != rectangle {
            renderer
                .queue
                .write_buffer(&self.geometry, 0, geometry_bytes(frame).as_flattened());
            self.rectangle = rectangle;
        }
        self.write_regions(&renderer.queue, &frame.regions);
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
    pub(crate) fn set_theme(&mut self, theme: Theme) {
        self.background = surface_background(Some(theme), self.configuration.alpha_mode);
    }

    pub(crate) fn draw<'a>(
        &mut self,
        renderer: &Renderer,
        content_size: (u32, u32),
        scene: Option<&SceneLayer>,
        layers: impl Iterator<Item = &'a Layer>,
    ) -> Result<bool> {
        let size = self.window.inner_size();
        let (width, height) = content_size;
        if size.width == 0 || size.height == 0 || width == 0 || height == 0 {
            return Ok(false);
        }
        self.configure(renderer, size.width, size.height);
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
                *self = renderer.window(Arc::clone(&self.window))?;
                self.window.request_redraw();
                return Ok(false);
            }
            CurrentSurfaceTexture::Timeout => {
                self.window.request_redraw();
                return Ok(false);
            }
            CurrentSurfaceTexture::Occluded => return Ok(false),
            CurrentSurfaceTexture::Validation => bail!("native drawable validation failed"),
        };
        renderer.queue.write_buffer(
            &self.viewport,
            0,
            [width as f32, height as f32]
                .map(f32::to_ne_bytes)
                .as_flattened(),
        );
        self.present(renderer, frame, scene, layers);
        Ok(true)
    }

    fn configure(&mut self, renderer: &Renderer, width: u32, height: u32) {
        if !self.configured
            || self.configuration.width != width
            || self.configuration.height != height
        {
            self.configuration.width = width;
            self.configuration.height = height;
            self.surface
                .configure(&renderer.device, &self.configuration);
            self.configured = true;
        }
    }

    fn present<'a>(
        &self,
        renderer: &Renderer,
        frame: wgpu::SurfaceTexture,
        scene: Option<&SceneLayer>,
        layers: impl Iterator<Item = &'a Layer>,
    ) {
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = renderer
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
                        load: wgpu::LoadOp::Clear(self.background),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            if let Some(scene) = scene {
                scene.draw(&mut pass, &self.scene_pipeline, &self.viewport_group);
            }
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(1, &self.viewport_group, &[]);
            for layer in layers {
                pass.set_bind_group(0, &layer.bind_group, &[]);
                pass.draw(0..4, 0..1);
            }
        }
        self.window.pre_present_notify();
        renderer.queue.submit([encoder.finish()]);
        renderer.queue.present(frame);
    }
}

#[cfg(target_os = "macos")]
fn metal_transparency_mode(modes: &[wgpu::CompositeAlphaMode]) -> Option<wgpu::CompositeAlphaMode> {
    // Core Animation consumes premultiplied alpha. wgpu 30's Metal backend still
    // advertises that CAMetalLayer mode as PostMultiplied (gfx-rs/wgpu#9922).
    [
        wgpu::CompositeAlphaMode::PreMultiplied,
        wgpu::CompositeAlphaMode::PostMultiplied,
    ]
    .into_iter()
    .find(|mode| modes.contains(mode))
}

fn surface_background(theme: Option<Theme>, mode: wgpu::CompositeAlphaMode) -> wgpu::Color {
    if cfg!(target_os = "macos")
        && matches!(
            mode,
            wgpu::CompositeAlphaMode::PreMultiplied | wgpu::CompositeAlphaMode::PostMultiplied
        )
    {
        return wgpu::Color::TRANSPARENT;
    }
    match theme {
        Some(Theme::Dark) => STONE,
        Some(Theme::Light) | None => PAPER,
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

#[cfg(test)]
mod tests {
    use std::{sync::mpsc, time::Duration};

    use subtract_scene::{Command, Scene};

    use super::*;

    #[test]
    fn rasterizes_ordered_display_list_rectangles_into_a_gpu_texture() {
        let renderer = Renderer::new().expect("initialize the renderer");
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let pipeline = scene::pipeline(
            &renderer.device,
            &renderer.scene_shader,
            &renderer.viewport_layout,
            format,
        );
        let viewport = renderer
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents: [4.0_f32, 3.0].map(f32::to_ne_bytes).as_flattened(),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let viewport = renderer
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &renderer.viewport_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: viewport.as_entire_binding(),
                }],
            });
        let mut layer = SceneLayer::default();
        renderer.update_scene(
            &mut layer,
            &Scene {
                width: 4,
                height: 3,
                commands: vec![
                    Command::Rect {
                        x: 0,
                        y: 0,
                        width: 4,
                        height: 3,
                        color: 0x0010_2030,
                    },
                    Command::Rect {
                        x: 2,
                        y: 1,
                        width: 1,
                        height: 1,
                        color: 0x0034_9bd5,
                    },
                ],
            },
        );
        let size = wgpu::Extent3d {
            width: 4,
            height: 3,
            depth_or_array_layers: 1,
        };
        let pixels = render_pixels(&renderer, format, size, wgpu::Color::BLACK, |pass| {
            layer.draw(pass, &pipeline, &viewport);
        });
        let foreground = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize + 2 * 4;
        assert_eq!(&pixels[..4], &[0x10, 0x20, 0x30, 255]);
        assert_eq!(
            &pixels[foreground..foreground + 4],
            &[0x34, 0x9b, 0xd5, 255]
        );
    }

    #[test]
    fn renders_retina_texels_with_premultiplied_composite_alpha() {
        let renderer = Renderer::new().expect("initialize the renderer");
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let pipeline = renderer.pipeline(format);
        let viewport = renderer
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents: [2.0_f32, 1.0].map(f32::to_ne_bytes).as_flattened(),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let viewport = renderer
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &renderer.viewport_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: viewport.as_entire_binding(),
                }],
            });
        let rgba = [
            [0, 255, 0, 255],
            [255, 255, 255, 128],
            [255, 0, 0, 0],
            [0, 0, 255, 255],
        ];
        let layer = renderer
            .layer(&Frame {
                id: 1,
                surface: 2,
                x: 0,
                y: 0,
                width: 2,
                height: 1,
                scale: 2,
                popup: false,
                reset: true,
                trace_id: None,
                regions: vec![Region {
                    x: 0,
                    y: 0,
                    width: 4,
                    height: 2,
                    rgba: rgba.as_flattened().repeat(2),
                }],
            })
            .expect("upload Retina pixels");
        let size = wgpu::Extent3d {
            width: 4,
            height: 2,
            depth_or_array_layers: 1,
        };
        let pixels = render_pixels(&renderer, format, size, wgpu::Color::TRANSPARENT, |pass| {
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &layer.bind_group, &[]);
            pass.set_bind_group(1, &viewport, &[]);
            pass.draw(0..4, 0..1);
        });
        let expected = [
            [0, 255, 0, 255],
            [128, 128, 128, 128],
            [0, 0, 0, 0],
            [0, 0, 255, 255],
        ];
        let second = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize;
        assert_eq!(&pixels[..16], expected.as_flattened());
        assert_eq!(&pixels[second..second + 16], expected.as_flattened());
    }

    fn render_pixels(
        renderer: &Renderer,
        format: wgpu::TextureFormat,
        size: wgpu::Extent3d,
        background: wgpu::Color,
        draw: impl FnOnce(&mut wgpu::RenderPass<'_>),
    ) -> Vec<u8> {
        let texture = renderer.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let row_stride = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let readback = renderer.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(size.height * row_stride),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = renderer.device.create_command_encoder(&Default::default());
        {
            let view = texture.create_view(&Default::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(background),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            draw(&mut pass);
        }
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row_stride),
                    rows_per_image: Some(size.height),
                },
            },
            size,
        );
        let submitted = renderer.queue.submit([encoder.finish()]);
        let pixels = readback.slice(..);
        let (tx, rx) = mpsc::channel();
        pixels.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        renderer
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submitted),
                timeout: Some(Duration::from_secs(5)),
            })
            .expect("finish rendering and GPU readback");
        rx.recv_timeout(Duration::from_secs(5))
            .expect("receive readback status")
            .expect("map texture readback");
        pixels
            .get_mapped_range()
            .expect("read GPU-rendered pixels")
            .to_vec()
    }
}
