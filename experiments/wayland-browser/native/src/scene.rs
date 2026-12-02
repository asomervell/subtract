//! Upload display-list geometry and rasterize it into the native drawable.

use subtract_scene::Scene;

const INSTANCE_ATTRIBUTES: [wgpu::VertexAttribute; 2] =
    wgpu::vertex_attr_array![0 => Uint32x4, 1 => Uint32];
const WORDS_PER_INSTANCE: usize = 5;

#[derive(Default)]
pub(crate) struct SceneLayer {
    instances: Option<wgpu::Buffer>,
    count: u32,
}

impl SceneLayer {
    pub(crate) fn update(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, scene: &Scene) {
        let vertices: Vec<_> = scene
            .rectangles()
            .into_iter()
            .map(|rect| [rect.x, rect.y, rect.width, rect.height, rect.color].map(u32::to_ne_bytes))
            .collect();
        self.count = vertices.len() as u32;
        let contents = vertices.as_flattened().as_flattened();
        if contents.is_empty() {
            return;
        }
        let size = contents.len() as u64;
        if self
            .instances
            .as_ref()
            .is_none_or(|buffer| buffer.size() < size)
        {
            self.instances = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Display-list rectangle instances"),
                size: size.next_power_of_two(),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if let Some(buffer) = &self.instances {
            queue.write_buffer(buffer, 0, contents);
        }
    }

    pub(crate) fn count(&self) -> u32 {
        self.count
    }

    pub(crate) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        pipeline: &wgpu::RenderPipeline,
        viewport: &wgpu::BindGroup,
    ) {
        if let Some(buffer) = &self.instances
            && self.count != 0
        {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, viewport, &[]);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..4, 0..self.count);
        }
    }
}

pub(crate) fn pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    viewport: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Display-list viewport"),
        bind_group_layouts: &[Some(viewport)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Display-list rectangle pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vertex"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: (WORDS_PER_INSTANCE * size_of::<u32>()) as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &INSTANCE_ATTRIBUTES,
            })],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fragment"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}
