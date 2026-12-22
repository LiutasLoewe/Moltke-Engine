//! Surface-independent 2D/isometric map rendering with `wgpu`.
//!
//! The renderer consumes immutable `moltke-presentation` snapshots. Geometry
//! preparation stays on the CPU; drawing is encoded into a caller-owned GPU
//! command encoder so a window host can manage its own surface and frame loop.

use bytemuck::{Pod, Zeroable};
use moltke_core::NodeId;
use moltke_presentation::MapRenderSnapshot;
use std::collections::BTreeMap;
use std::fmt;

const MAP_SHADER: &str = r#"
struct EdgeVertexInput {
    @location(0) position: vec2<f32>,
    @location(1) color: vec4<f32>,
};

struct EdgeVertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_edge_main(input: EdgeVertexInput) -> EdgeVertexOutput {
    var output: EdgeVertexOutput;
    output.position = vec4<f32>(input.position, 0.0, 1.0);
    output.color = input.color;
    return output;
}

struct NodeVertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) local_position: vec2<f32>,
    @location(1) fill_color: vec4<f32>,
    @location(2) border_color: vec4<f32>,
    @location(3) inner_scale: f32,
};

const QUAD_VERTICES = array<vec2<f32>, 6>(
    vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0),
);

@vertex
fn vs_node_main(
    @builtin(vertex_index) vertex_index: u32,
    @location(0) center: vec2<f32>,
    @location(1) radius: vec2<f32>,
    @location(2) inner_scale: f32,
    @location(3) fill_color: vec4<f32>,
    @location(4) border_color: vec4<f32>,
) -> NodeVertexOutput {
    let local_position = QUAD_VERTICES[vertex_index];
    var output: NodeVertexOutput;
    output.position = vec4<f32>(center + local_position * radius, 0.0, 1.0);
    output.local_position = local_position;
    output.fill_color = fill_color;
    output.border_color = border_color;
    output.inner_scale = inner_scale;
    return output;
}

@fragment
fn fs_edge_main(input: EdgeVertexOutput) -> @location(0) vec4<f32> {
    return input.color;
}

@fragment
fn fs_node_main(input: NodeVertexOutput) -> @location(0) vec4<f32> {
    let distance = length(input.local_position);
    let edge_width = max(fwidth(distance), 0.00001);
    let outer_coverage = 1.0 - smoothstep(1.0 - edge_width, 1.0 + edge_width, distance);
    var border_mix = 1.0;
    if input.inner_scale >= 1.0 {
        border_mix = 0.0;
    } else if input.inner_scale > 0.0 {
        border_mix = smoothstep(
            input.inner_scale - edge_width,
            input.inner_scale + edge_width,
            distance,
        );
    }
    let color = mix(input.fill_color, input.border_color, border_mix);
    return vec4<f32>(color.rgb, color.a * outer_coverage);
}
"#;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MapProjection {
    TopDown,
    Isometric,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderSettings {
    pub projection: MapProjection,
    /// Scale applied after the map has been fitted to the viewport.
    pub camera_zoom: f32,
    /// Normalized device-coordinate offset applied after fitting and zoom.
    pub camera_offset: [f32; 2],
    pub node_radius_px: f32,
    pub border_width_px: f32,
    pub edge_width_px: f32,
    pub edge_rgba: [u8; 4],
    pub background_rgba: [u8; 4],
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            projection: MapProjection::TopDown,
            camera_zoom: 1.0,
            camera_offset: [0.0, 0.0],
            node_radius_px: 5.0,
            border_width_px: 1.5,
            edge_width_px: 1.25,
            edge_rgba: [55, 59, 66, 255],
            background_rgba: [21, 25, 31, 255],
        }
    }
}

impl RenderSettings {
    fn validate(self) -> Result<(), RendererError> {
        for (name, value) in [
            ("camera zoom", self.camera_zoom),
            ("node radius", self.node_radius_px),
            ("border width", self.border_width_px),
            ("edge width", self.edge_width_px),
        ] {
            if !(0.0..=256.0).contains(&value) {
                return Err(RendererError::InvalidSize(name));
            }
        }
        if self.camera_zoom < 0.05
            || self.camera_zoom > 64.0
            || self
                .camera_offset
                .iter()
                .any(|value| !value.is_finite() || value.abs() > 64.0)
        {
            return Err(RendererError::InvalidSize("camera transform"));
        }
        Ok(())
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, PartialEq, Zeroable)]
pub struct RenderVertex {
    pub position: [f32; 2],
    pub color: [f32; 4],
}

impl RenderVertex {
    const ATTRIBUTES: [wgpu::VertexAttribute; 2] =
        wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x4];

    const fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRIBUTES,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, PartialEq, Zeroable)]
struct NodeInstance {
    center: [f32; 2],
    radius: [f32; 2],
    inner_scale: f32,
    fill_color: [f32; 4],
    border_color: [f32; 4],
}

impl NodeInstance {
    const ATTRIBUTES: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
        0 => Float32x2,
        1 => Float32x2,
        2 => Float32,
        3 => Float32x4,
        4 => Float32x4
    ];

    const fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &Self::ATTRIBUTES,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapMesh {
    vertices: Vec<RenderVertex>,
    nodes: Vec<NodeInstance>,
    node_positions: BTreeMap<NodeId, [f32; 2]>,
    node_count: usize,
    edge_count: usize,
    visible_node_count: usize,
    visible_edge_count: usize,
    background_rgba: [u8; 4],
    view: Option<MapView>,
}

/// How map coordinates were placed on screen, kept so clicks can be mapped back.
#[derive(Clone, Copy, Debug, PartialEq)]
struct MapView {
    center: [f64; 2],
    /// Normalized device units per map unit, after fitting and zoom.
    scale: [f64; 2],
    offset: [f64; 2],
}

impl MapMesh {
    pub fn vertices(&self) -> &[RenderVertex] {
        &self.vertices
    }

    pub fn node_count(&self) -> usize {
        self.node_count
    }

    pub fn edge_count(&self) -> usize {
        self.edge_count
    }

    pub fn visible_node_count(&self) -> usize {
        self.visible_node_count
    }

    pub fn visible_edge_count(&self) -> usize {
        self.visible_edge_count
    }

    pub fn node_instance_count(&self) -> usize {
        self.nodes.len()
    }

    /// Returns fitted normalized device coordinates by node ID. A host can
    /// use these same positions for hit testing and labels around the GPU map.
    pub fn node_positions(&self) -> &BTreeMap<NodeId, [f32; 2]> {
        &self.node_positions
    }

    /// Converts normalized device coordinates back to map `x`/`y`, including
    /// the current camera. Returns `None` when the drawn layout has no unique
    /// map coordinates: isometric maps, empty maps, and maps with nodes that
    /// have no position.
    pub fn map_position(&self, ndc: [f32; 2]) -> Option<[f64; 2]> {
        let view = self.view?;
        Some([
            view.center[0] + (f64::from(ndc[0]) - view.offset[0]) / view.scale[0],
            view.center[1] - (f64::from(ndc[1]) - view.offset[1]) / view.scale[1],
        ])
    }
}

/// Converts a presentation snapshot to a stable triangle mesh. Nodes without
/// positions use a deterministic row-major fallback layout. Isometric mode
/// projects all three integer coordinates into the 2D map plane.
pub fn build_map_mesh(
    snapshot: &MapRenderSnapshot,
    viewport: [u32; 2],
    settings: RenderSettings,
) -> Result<MapMesh, RendererError> {
    settings.validate()?;
    if viewport[0] == 0 || viewport[1] == 0 {
        return Err(RendererError::InvalidViewport(viewport));
    }

    let projected = projected_positions(snapshot, settings.projection)?;
    let (mut positions, fit) = fit_positions(projected, viewport);
    let view = fit
        .filter(|_| {
            settings.projection == MapProjection::TopDown
                && snapshot.nodes.iter().all(|node| node.position.is_some())
        })
        .map(|(center, scale)| {
            let zoom = f64::from(settings.camera_zoom);
            MapView {
                center,
                scale: [
                    scale * zoom * 2.0 / f64::from(viewport[0]),
                    scale * zoom * 2.0 / f64::from(viewport[1]),
                ],
                offset: settings.camera_offset.map(f64::from),
            }
        });
    for position in positions.values_mut() {
        position[0] = position[0] * settings.camera_zoom + settings.camera_offset[0];
        position[1] = position[1] * settings.camera_zoom + settings.camera_offset[1];
    }
    let mut vertices = Vec::new();
    let mut nodes = Vec::new();
    // Keep initial allocations bounded: a zoomed-in view may only need a
    // small fraction of a large scenario's edges and nodes.
    vertices.reserve(snapshot.edges.len().min(1_024) * 6);
    nodes.reserve(snapshot.nodes.len().min(1_024));
    let edge_margin = [
        settings.edge_width_px.max(0.5) / viewport[0] as f32,
        settings.edge_width_px.max(0.5) / viewport[1] as f32,
    ];
    let node_radius_px = settings.node_radius_px + settings.border_width_px;
    let node_margin = [
        node_radius_px * 2.0 / viewport[0] as f32,
        node_radius_px * 2.0 / viewport[1] as f32,
    ];
    let mut visible_edge_count = 0;
    let mut visible_node_count = 0;

    for edge in &snapshot.edges {
        let from = positions
            .get(&edge.from)
            .copied()
            .ok_or(RendererError::MissingNode(edge.from))?;
        let to = positions
            .get(&edge.to)
            .copied()
            .ok_or(RendererError::MissingNode(edge.to))?;
        if !segment_intersects_viewport(from, to, edge_margin) {
            continue;
        }
        push_segment(
            &mut vertices,
            from,
            to,
            settings.edge_width_px,
            settings.edge_rgba,
            viewport,
        );
        visible_edge_count += 1;
    }

    for node in &snapshot.nodes {
        let center = positions
            .get(&node.id)
            .copied()
            .ok_or(RendererError::MissingNode(node.id))?;
        if !point_intersects_viewport(center, node_margin) {
            continue;
        }
        visible_node_count += 1;
        if node_radius_px > 0.0 {
            let fill_color = node
                .style
                .fill_rgba
                .map(|channel| f32::from(channel) / 255.0);
            let border_color = node
                .style
                .border_rgba
                .map(|channel| f32::from(channel) / 255.0);
            nodes.push(NodeInstance {
                center,
                radius: [
                    node_radius_px * 2.0 / viewport[0] as f32,
                    node_radius_px * 2.0 / viewport[1] as f32,
                ],
                inner_scale: settings.node_radius_px / node_radius_px,
                fill_color,
                border_color,
            });
        }
    }

    if vertices.len() > u32::MAX as usize {
        return Err(RendererError::MeshTooLarge);
    }
    Ok(MapMesh {
        vertices,
        nodes,
        node_positions: positions,
        node_count: snapshot.nodes.len(),
        edge_count: snapshot.edges.len(),
        visible_node_count,
        visible_edge_count,
        background_rgba: settings.background_rgba,
        view,
    })
}

fn point_intersects_viewport(point: [f32; 2], margin: [f32; 2]) -> bool {
    point[0] >= -1.0 - margin[0]
        && point[0] <= 1.0 + margin[0]
        && point[1] >= -1.0 - margin[1]
        && point[1] <= 1.0 + margin[1]
}

fn segment_intersects_viewport(start: [f32; 2], end: [f32; 2], margin: [f32; 2]) -> bool {
    start[0].max(end[0]) >= -1.0 - margin[0]
        && start[0].min(end[0]) <= 1.0 + margin[0]
        && start[1].max(end[1]) >= -1.0 - margin[1]
        && start[1].min(end[1]) <= 1.0 + margin[1]
}

fn projected_positions(
    snapshot: &MapRenderSnapshot,
    projection: MapProjection,
) -> Result<BTreeMap<NodeId, [f64; 2]>, RendererError> {
    if snapshot.nodes.is_empty() {
        return Ok(BTreeMap::new());
    }
    let use_positions = snapshot.nodes.iter().all(|node| node.position.is_some());
    let columns = (snapshot.nodes.len() as f64).sqrt().ceil().max(1.0);
    let mut result = BTreeMap::new();

    for (index, node) in snapshot.nodes.iter().enumerate() {
        if result.contains_key(&node.id) {
            return Err(RendererError::DuplicateNode(node.id));
        }
        let point = if use_positions {
            let position = node
                .position
                .ok_or(RendererError::MissingPosition(node.id))?;
            let x = position.x as f64;
            let y = position.y as f64;
            let z = position.z as f64;
            match projection {
                MapProjection::TopDown => [x, y],
                MapProjection::Isometric => [
                    (x - y) * std::f64::consts::FRAC_1_SQRT_2,
                    (x + y) * 0.353_553_390_593_273_8 - z * 0.866_025_403_784_438_6,
                ],
            }
        } else {
            let row = (index as f64 / columns).floor();
            let column = index as f64 - row * columns;
            [column, row]
        };
        result.insert(node.id, point);
    }
    Ok(result)
}

/// Fits points into the viewport. Also returns the map center and the scale in
/// pixels per map unit, or `None` for an empty map.
#[allow(clippy::type_complexity)]
fn fit_positions(
    points: BTreeMap<NodeId, [f64; 2]>,
    viewport: [u32; 2],
) -> (BTreeMap<NodeId, [f32; 2]>, Option<([f64; 2], f64)>) {
    if points.is_empty() {
        return (BTreeMap::new(), None);
    }
    let min_x = points
        .values()
        .map(|point| point[0])
        .fold(f64::INFINITY, f64::min);
    let max_x = points
        .values()
        .map(|point| point[0])
        .fold(f64::NEG_INFINITY, f64::max);
    let min_y = points
        .values()
        .map(|point| point[1])
        .fold(f64::INFINITY, f64::min);
    let max_y = points
        .values()
        .map(|point| point[1])
        .fold(f64::NEG_INFINITY, f64::max);
    let span_x = max_x - min_x;
    let span_y = max_y - min_y;
    let available_width = f64::from(viewport[0]) * 0.9;
    let available_height = f64::from(viewport[1]) * 0.9;
    let scale_x = if span_x > 0.0 {
        available_width / span_x
    } else {
        f64::INFINITY
    };
    let scale_y = if span_y > 0.0 {
        available_height / span_y
    } else {
        f64::INFINITY
    };
    let scale = scale_x.min(scale_y);
    let scale = if scale.is_finite() { scale } else { 1.0 };
    let center_x = (min_x + max_x) * 0.5;
    let center_y = (min_y + max_y) * 0.5;
    let half_width = f64::from(viewport[0]) * 0.5;
    let half_height = f64::from(viewport[1]) * 0.5;

    let positions = points
        .into_iter()
        .map(|(id, point)| {
            let pixel_x = (point[0] - center_x) * scale + half_width;
            let pixel_y = (point[1] - center_y) * scale + half_height;
            let ndc = [
                (pixel_x / half_width - 1.0) as f32,
                (1.0 - pixel_y / half_height) as f32,
            ];
            (id, ndc)
        })
        .collect();
    (positions, Some(([center_x, center_y], scale)))
}

fn push_segment(
    vertices: &mut Vec<RenderVertex>,
    start: [f32; 2],
    end: [f32; 2],
    width_px: f32,
    color: [u8; 4],
    viewport: [u32; 2],
) {
    let start_px = [
        (start[0] + 1.0) * viewport[0] as f32 * 0.5,
        (1.0 - start[1]) * viewport[1] as f32 * 0.5,
    ];
    let end_px = [
        (end[0] + 1.0) * viewport[0] as f32 * 0.5,
        (1.0 - end[1]) * viewport[1] as f32 * 0.5,
    ];
    let delta = [end_px[0] - start_px[0], end_px[1] - start_px[1]];
    let length = delta[0].hypot(delta[1]);
    let half = width_px.max(0.5) * 0.5;
    let normal = if length > f32::EPSILON {
        [-delta[1] / length * half, delta[0] / length * half]
    } else {
        [half, half]
    };
    let offset = [
        normal[0] * 2.0 / viewport[0] as f32,
        -normal[1] * 2.0 / viewport[1] as f32,
    ];
    let a = [start[0] + offset[0], start[1] + offset[1]];
    let b = [start[0] - offset[0], start[1] - offset[1]];
    let c = [end[0] - offset[0], end[1] - offset[1]];
    let d = [end[0] + offset[0], end[1] + offset[1]];
    push_quad(vertices, a, b, c, d, color);
}

fn push_quad(
    vertices: &mut Vec<RenderVertex>,
    top_left: [f32; 2],
    top_right: [f32; 2],
    bottom_right: [f32; 2],
    bottom_left: [f32; 2],
    rgba: [u8; 4],
) {
    let color = rgba.map(|channel| f32::from(channel) / 255.0);
    for position in [
        top_left,
        top_right,
        bottom_right,
        top_left,
        bottom_right,
        bottom_left,
    ] {
        vertices.push(RenderVertex { position, color });
    }
}

/// GPU pipeline that draws map meshes into any compatible color attachment.
pub struct GpuMapRenderer {
    edge_pipeline: wgpu::RenderPipeline,
    node_pipeline: wgpu::RenderPipeline,
    format: wgpu::TextureFormat,
    edge_buffer: Option<wgpu::Buffer>,
    node_buffer: Option<wgpu::Buffer>,
    edge_capacity: u64,
    node_capacity: u64,
}

impl GpuMapRenderer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("moltke-map-shader"),
            source: wgpu::ShaderSource::Wgsl(MAP_SHADER.into()),
        });
        let edge_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("moltke-map-edge-pipeline"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_edge_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[RenderVertex::layout()],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_edge_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview: None,
            cache: None,
        });
        let node_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("moltke-map-node-pipeline"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_node_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[NodeInstance::layout()],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_node_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview: None,
            cache: None,
        });
        Self {
            edge_pipeline,
            node_pipeline,
            format,
            edge_buffer: None,
            node_buffer: None,
            edge_capacity: 0,
            node_capacity: 0,
        }
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Uploads a prepared map mesh into reusable GPU buffers. Hosts with a
    /// custom render pass can call this during their preparation stage and
    /// then use [`Self::paint`] inside that pass.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mesh: &MapMesh,
    ) -> Result<(), RendererError> {
        if u32::try_from(mesh.vertices.len()).is_err() || u32::try_from(mesh.nodes.len()).is_err() {
            return Err(RendererError::MeshTooLarge);
        }
        update_reused_buffer(
            device,
            queue,
            &mut self.edge_buffer,
            &mut self.edge_capacity,
            bytemuck::cast_slice(&mesh.vertices),
            "moltke-map-edges",
        )?;
        update_reused_buffer(
            device,
            queue,
            &mut self.node_buffer,
            &mut self.node_capacity,
            bytemuck::cast_slice(&mesh.nodes),
            "moltke-map-nodes",
        )?;
        Ok(())
    }

    /// Draws a prepared mesh without starting or clearing a render pass. This
    /// lets an egui/wgpu host compose the map with interface elements.
    pub fn paint(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        mesh: &MapMesh,
    ) -> Result<(), RendererError> {
        let vertex_count =
            u32::try_from(mesh.vertices.len()).map_err(|_| RendererError::MeshTooLarge)?;
        let node_count =
            u32::try_from(mesh.nodes.len()).map_err(|_| RendererError::MeshTooLarge)?;
        if vertex_count > 0 {
            pass.set_pipeline(&self.edge_pipeline);
            let buffer = self
                .edge_buffer
                .as_ref()
                .ok_or(RendererError::MeshTooLarge)?;
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..vertex_count, 0..1);
        }
        if node_count > 0 {
            pass.set_pipeline(&self.node_pipeline);
            let buffer = self
                .node_buffer
                .as_ref()
                .ok_or(RendererError::MeshTooLarge)?;
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..6, 0..node_count);
        }
        Ok(())
    }

    /// Encodes one map pass. The caller owns surface acquisition, submission,
    /// and presentation, so this renderer can run in a window or offscreen host.
    /// Edge storage and one compact instance record per node are reused between
    /// frames. Encode one map per queue submission for predictable write order.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        mesh: &MapMesh,
    ) -> Result<(), RendererError> {
        self.prepare(device, queue, mesh)?;
        let clear = mesh
            .background_rgba
            .map(|channel| f64::from(channel) / 255.0);
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: clear[0],
                    g: clear[1],
                    b: clear[2],
                    a: clear[3],
                }),
                store: wgpu::StoreOp::Store,
            },
        })];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("moltke-map-pass"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        self.paint(&mut pass, mesh)?;
        drop(pass);
        Ok(())
    }
}

fn update_reused_buffer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buffer: &mut Option<wgpu::Buffer>,
    capacity: &mut u64,
    contents: &[u8],
    label: &'static str,
) -> Result<(), RendererError> {
    if contents.is_empty() {
        return Ok(());
    }
    let required = u64::try_from(contents.len()).map_err(|_| RendererError::MeshTooLarge)?;
    if required > *capacity {
        let maximum = device.limits().max_buffer_size;
        let new_capacity = required
            .checked_next_power_of_two()
            .filter(|candidate| *candidate <= maximum)
            .unwrap_or(required);
        if new_capacity > maximum {
            return Err(RendererError::MeshTooLarge);
        }
        *buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: new_capacity,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));
        *capacity = new_capacity;
    }
    let buffer = buffer.as_ref().ok_or(RendererError::MeshTooLarge)?;
    queue.write_buffer(buffer, 0, contents);
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RendererError {
    InvalidViewport([u32; 2]),
    InvalidSize(&'static str),
    MissingPosition(NodeId),
    MissingNode(NodeId),
    DuplicateNode(NodeId),
    MeshTooLarge,
}

impl fmt::Display for RendererError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "map rendering failed: {self:?}")
    }
}

impl std::error::Error for RendererError {}

#[cfg(test)]
mod tests {
    use super::*;
    use moltke_core::{EdgeId, NodeId, Position3, Tick};
    use moltke_presentation::{MapModeId, NodeStyle, RenderEdge, RenderNode};
    use std::collections::BTreeSet;

    fn node(id: u32, x: i64, y: i64) -> RenderNode {
        RenderNode {
            id: NodeId(id),
            key: format!("node.{id}"),
            position: Some(Position3 { x, y, z: 0 }),
            tags: BTreeSet::new(),
            style: NodeStyle {
                fill_rgba: [180, 40, 40, 255],
                border_rgba: [20, 20, 20, 255],
            },
        }
    }

    #[test]
    fn wgsl_shaders_parse_and_validate() {
        let module = naga::front::wgsl::parse_str(MAP_SHADER).expect("valid WGSL");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("shader module passes validation");
    }

    #[test]
    fn map_positions_invert_the_drawn_layout_under_any_camera() {
        let snapshot = MapRenderSnapshot {
            mode: MapModeId::new("political").expect("valid mode ID"),
            tick: Tick(0),
            nodes: vec![node(1, 180, 160), node(2, 430, 210), node(3, -90, 470)],
            edges: Vec::new(),
        };
        for (camera_zoom, camera_offset) in [(1.0, [0.0, 0.0]), (3.5, [0.4, -0.7])] {
            let settings = RenderSettings {
                camera_zoom,
                camera_offset,
                ..RenderSettings::default()
            };
            let mesh = build_map_mesh(&snapshot, [900, 500], settings).expect("valid mesh");
            for node in &snapshot.nodes {
                let expected = node.position.expect("positioned node");
                let actual = mesh
                    .map_position(mesh.node_positions()[&node.id])
                    .expect("top-down map");
                assert!((actual[0] - expected.x as f64).abs() < 0.01, "{actual:?}");
                assert!((actual[1] - expected.y as f64).abs() < 0.01, "{actual:?}");
            }
        }
        let isometric = RenderSettings {
            projection: MapProjection::Isometric,
            ..RenderSettings::default()
        };
        let mesh = build_map_mesh(&snapshot, [900, 500], isometric).expect("valid mesh");
        assert_eq!(mesh.map_position([0.0, 0.0]), None);
    }

    #[test]
    fn mesh_contains_edge_vertices_and_styled_node_instances_in_stable_order() {
        let snapshot = MapRenderSnapshot {
            mode: MapModeId::new("political").expect("valid mode ID"),
            tick: Tick(3),
            nodes: vec![node(1, 0, 0), node(2, 10, 0)],
            edges: vec![RenderEdge {
                id: EdgeId(7),
                from: NodeId(1),
                to: NodeId(2),
                base_cost: 1,
                tags: BTreeSet::new(),
            }],
        };
        let mesh = build_map_mesh(&snapshot, [800, 600], RenderSettings::default())
            .expect("valid map mesh");
        assert_eq!(mesh.node_count(), 2);
        assert_eq!(mesh.edge_count(), 1);
        assert_eq!(mesh.vertices().len(), 6);
        assert_eq!(mesh.node_instance_count(), 2);
        assert_eq!(
            mesh,
            build_map_mesh(&snapshot, [800, 600], RenderSettings::default()).expect("repeat mesh")
        );
    }

    #[test]
    fn camera_zoom_and_offset_transform_fitted_nodes() {
        let snapshot = MapRenderSnapshot {
            mode: MapModeId::new("political").expect("valid mode ID"),
            tick: Tick(0),
            nodes: vec![node(1, 0, 0), node(2, 10, 0)],
            edges: Vec::new(),
        };
        let fitted =
            build_map_mesh(&snapshot, [800, 600], RenderSettings::default()).expect("fitted map");
        let camera = build_map_mesh(
            &snapshot,
            [800, 600],
            RenderSettings {
                camera_zoom: 2.0,
                camera_offset: [0.25, -0.5],
                ..RenderSettings::default()
            },
        )
        .expect("camera-transformed map");

        for node_id in [NodeId(1), NodeId(2)] {
            let before = fitted.node_positions()[&node_id];
            let after = camera.node_positions()[&node_id];
            assert!((after[0] - (before[0] * 2.0 + 0.25)).abs() < 0.0001);
            assert!((after[1] - (before[1] * 2.0 - 0.5)).abs() < 0.0001);
        }
    }

    #[test]
    fn camera_culls_offscreen_geometry_but_keeps_all_node_positions() {
        let snapshot = MapRenderSnapshot {
            mode: MapModeId::new("political").expect("valid mode ID"),
            tick: Tick(0),
            nodes: vec![node(1, 0, 0), node(2, 10, 0), node(3, 20, 0)],
            edges: vec![
                RenderEdge {
                    id: EdgeId(1),
                    from: NodeId(1),
                    to: NodeId(2),
                    base_cost: 1,
                    tags: BTreeSet::new(),
                },
                RenderEdge {
                    id: EdgeId(2),
                    from: NodeId(2),
                    to: NodeId(3),
                    base_cost: 1,
                    tags: BTreeSet::new(),
                },
            ],
        };
        let mesh = build_map_mesh(
            &snapshot,
            [800, 600],
            RenderSettings {
                camera_offset: [1.5, 0.0],
                ..RenderSettings::default()
            },
        )
        .expect("valid culled map mesh");

        assert_eq!(mesh.node_count(), 3);
        assert_eq!(mesh.edge_count(), 2);
        assert_eq!(mesh.visible_node_count(), 1);
        assert_eq!(mesh.visible_edge_count(), 1);
        assert_eq!(mesh.node_instance_count(), 1);
        assert_eq!(mesh.vertices().len(), 6);
        assert_eq!(mesh.node_positions().len(), 3);
    }

    #[test]
    fn mesh_builder_rejects_zero_size_viewports_and_missing_edge_nodes() {
        let mut snapshot = MapRenderSnapshot {
            mode: MapModeId::new("political").expect("valid mode ID"),
            tick: Tick(0),
            nodes: vec![node(1, 0, 0)],
            edges: Vec::new(),
        };
        assert_eq!(
            build_map_mesh(&snapshot, [0, 600], RenderSettings::default()),
            Err(RendererError::InvalidViewport([0, 600]))
        );
        snapshot.edges.push(RenderEdge {
            id: EdgeId(1),
            from: NodeId(1),
            to: NodeId(2),
            base_cost: 1,
            tags: BTreeSet::new(),
        });
        assert_eq!(
            build_map_mesh(&snapshot, [800, 600], RenderSettings::default()),
            Err(RendererError::MissingNode(NodeId(2)))
        );
    }

    #[test]
    fn mesh_builder_rejects_duplicate_node_ids() {
        let snapshot = MapRenderSnapshot {
            mode: MapModeId::new("political").expect("valid mode ID"),
            tick: Tick(0),
            nodes: vec![node(1, 0, 0), node(1, 2, 0)],
            edges: Vec::new(),
        };
        assert_eq!(
            build_map_mesh(&snapshot, [800, 600], RenderSettings::default()),
            Err(RendererError::DuplicateNode(NodeId(1)))
        );
    }

    #[test]
    fn zero_radius_markers_do_not_allocate_instances() {
        let snapshot = MapRenderSnapshot {
            mode: MapModeId::new("political").expect("valid mode ID"),
            tick: Tick(0),
            nodes: vec![node(1, 0, 0)],
            edges: Vec::new(),
        };
        let settings = RenderSettings {
            node_radius_px: 0.0,
            border_width_px: 0.0,
            ..RenderSettings::default()
        };
        let mesh = build_map_mesh(&snapshot, [800, 600], settings).expect("valid map mesh");
        assert_eq!(mesh.node_count(), 1);
        assert_eq!(mesh.node_instance_count(), 0);
    }
}
