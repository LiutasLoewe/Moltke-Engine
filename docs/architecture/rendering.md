# Rendering interface

`moltke-presentation` produces immutable `MapRenderSnapshot` values. The `moltke-renderer` crate converts a snapshot into a CPU triangle mesh, then encodes a `wgpu` render pass. It never mutates simulation state or owns the application's window and frame loop.

## Current coverage

- Top-down and isometric projection from integer 3D node positions.
- A stable fallback grid when some map nodes have no position.
- Tag-driven node fill and border colors already selected by the presentation snapshot.
- Graph links as line quads and map nodes as anti-aliased bordered circles.
- Viewport fitting and a configurable background color.
- Reused GPU storage for edge vertices and compact node instances; nodes are drawn with one instanced quad each.

The output is a graph view. It does not yet draw province-border polygons, raster terrain/heightmaps, labels through a GPU text atlas, or animated units. The desktop `moltke-app` still renders with egui and does not instantiate this renderer. These remain 1.0 roadmap work.

## Host integration

The host creates a device, queue, render target, and renderer for the target format. On each frame it builds a mesh from the current immutable presentation snapshot, encodes the pass into the host's command encoder, then submits and presents the frame itself:

```rust,ignore
let mesh = build_map_mesh(&snapshot, [width, height], settings)?;
renderer.render(&device, &queue, &mut encoder, &target_view, &mesh)?;
queue.submit(Some(encoder.finish()));
frame.present();
```

The host handles surface resize/recovery, event processing, camera input, and device-loss reporting. This keeps the renderer usable for a windowed game, an editor, or an off-screen preview. `wgpu` is configured with DX12, Metal, Vulkan, and GLES backends; the current renderer API is surface-independent.

## Determinism boundary

Projection and mesh construction are presentation work. Floating-point trigonometry and GPU rasterization are not used in authoritative state, command ordering, saves, or replay hashes. A game must keep all state changes in the deterministic simulation and pass snapshots to the renderer.

The first implementation creates edge geometry and compact node instances for every snapshot, then uploads them on each render call. The GPU buffers are reused, but the CPU mesh and upload are not yet incremental. Large-map batching, viewport culling, zoom/pan camera transforms, polygon boundary geometry, and app integration are required before calling this a production world-map renderer.
