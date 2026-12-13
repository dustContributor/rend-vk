# rend-vk

`rend-vk` is a low-level Vulkan 1.3 rendering backend written in Rust. It ships as:

- a standalone windowed demo in the `demo` workspace package (`demo/src/main.rs`), and
- the `rend_vk` library crate, built as both `rlib` and `cdylib` for native Rust and JVM/JNI clients.

The renderer emphasizes explicit Vulkan resource lifetimes, role-derived image barriers, and a pipeline graph that can be changed in JSON without recompiling the engine.

## Features

- Vulkan 1.3 instance/device/swapchain setup using `ash`, including dynamic rendering and synchronization 2.
- Data-driven pipeline stages described in JSON files: `render`, `blit`, and reusable `include` sub-pipelines.
- Automatic barrier generation for image resources. See `src/pipeline/barrier_gen.rs`.
- Chunked device allocator with a dedicated path for larger allocations.
- Deferred PBR pipeline with a G-buffer, cascaded directional shadows, ambient occlusion, lighting, skybox, a Nuklear pass, and final composite. See `pipeline.json` and the included JSON files for the currently enabled stages.
- Reverse-Z projection with an infinite far plane; depth `1.0` is near and `0.0` is infinity.
- Mipmap-aware texture staging and upload completion through timeline semaphores.
- Resource/task batching with packed shader-resource writes. See `src/shader_resource.rs`, `src/updater.rs`, and `src/render_task.rs`.
- Debug-utils object names and stage labels, optional Khronos validation, and shader debug output support.
- A JNI export surface for JVM clients using packed C structs.
- Window-system independence in the library: winit/X11 are dependencies of the demo package only.

## Requirements

- A Rust toolchain supporting the edition declared in `Cargo.toml`.
- A Vulkan 1.3-capable GPU and driver, plus the Vulkan loader. The exact enabled feature set is defined in `renderer::make_device` (`src/renderer.rs`); use `vulkaninfo` to check device support.
- `glslangValidator` on `PATH`. Shaders are compiled during renderer construction (`Pipeline::load` inside `make_renderer`); compilation fails if the compiler is missing.
- Linux/X11 is the primary target for the demo. It uses `winit`'s X11 backend (`x11-dl` is pulled in transitively) and requires a working X11 display. The library has no window-system dependency; clients supply their own surface callback.
- The demo's initialization flags in `demo/src/main.rs` set vsync, debug, and validation to `true`. `make_instance` registers `VK_LAYER_KHRONOS_validation` only when both debug and validation are enabled. Install the validation layers or change those flags if you want to run without them.

## Build and run

Run all commands from the repository root: `pipeline.json`, `log4rs.yaml`, the shaders, and generated SPIR-V are resolved relative to the current working directory.

```bash
cargo build -p rend-vk   # library only; no winit/X11 dependencies
cargo build              # library + demo (default workspace members)
cargo build --release
cargo run                # demo; equivalent to `cargo run -p rend-vk-demo`
```

`cargo build --release` produces an optimized build. The demo's vsync, debug, and validation flags are set in `demo/src/main.rs`; validation can also be requested at loader level with `VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation cargo run`.

The demo creates its window, textures, and geometry in `demo/src/main.rs`, so no external model or texture assets are required. Logging destinations and levels are configured in `log4rs.yaml`.

`cargo tree -p rend-vk` shows the library dependency graph without winit, X11, ash-window, or raw-window-handle; `cargo tree -p rend-vk-demo` shows the windowing dependencies on the executable package.

## Pipeline configuration

`pipeline.json` is the root graph. Each pipeline file has four top-level sections:

| Section | Purpose |
| --- | --- |
| `targets` | Named render targets with a `VkFormat` name, mip `level`, and `width`/`height`. |
| `programs` | Shader programs referencing filenames in `shader/` (`vertex`, `fragment`, optional `geometry`). |
| `sharedState` | Reusable pipeline state blocks referenced by passes with `"type": "reference"`. |
| `passes` | Ordered stages. `render` draws a task batch, `blit` copies/resamples a target, and `include` splices in another JSON pipeline. |

Sizes may be integer pixels or normalized floating-point values. Positive fractions scale with the internal render resolution; negative fractions scale with the external swapchain resolution. Set `isDisabled` to `true` to skip a `render` or `blit` stage without deleting it. On an `include`, `isDisabled` only skips the included passes; the file is still read and its targets, programs, and shared state are merged.

The root graph in `pipeline.json` composes a G-buffer, SAO and CSM sub-pipelines, lighting passes, and a final composite to the swapchain. Enabled stages run in JSON order; `isDisabled` leaves a stage in the file without executing it.

Image layouts, stage/access masks, and barriers are derived from each stage's use of an attachment as a read or a write. Writing and sampling the same image/mip in one pass is rejected at load time.

## Shaders

GLSL sources live in `shader/`; shared include files use the `.glsl.frag` suffix just to assign them a stage for tooling to validate them properly. At startup, `Pipeline::load` invokes `glslangValidator` once per unique shader, using defines for Vulkan and external-compiler builds, and then loads the resulting SPIR-V. See `src/pipeline/load.rs` for the exact compiler invocation and output location.

`shader/csm.json` and `shader/sao.json` are JSON sub-pipelines, not shader code.

## Repository layout

This is a map of major areas, not an exhaustive inventory; the source tree is authoritative.

| Path | Contents |
| --- | --- |
| `demo/src/main.rs` | Standalone demo: window setup, procedural scene, resources, and frame callbacks. |
| `demo/src/window.rs` | winit event loop used only by the demo executable. |
| `src/renderer.rs` | Renderer construction, device setup, frame loop, mesh/texture factories, and task queue. |
| `src/context.rs`, `src/swapchain.rs` | Vulkan handles, debug helpers, presentation, and swapchain attachments. |
| `src/pipeline/` | JSON loader, render/blit stages, attachments, descriptors, samplers, state conversion, and barrier generation. |
| `src/buffer.rs` | Chunked device allocator, big-allocation path, and mapped device buffers. |
| `src/texture.rs`, `src/shader.rs`, `src/format.rs` | Image uploads, shader modules, and format conversions/classification. |
| `src/shader_resource.rs`, `src/updater.rs`, `src/render_task.rs` | Packed shader resources, GPU writes, and batched render tasks. |
| `src/debug.rs` | Vulkan debug-utils helpers. |
| `src/java_api.rs` | C/JNI exports for JVM clients. |
| `pipeline.json`, `shader/*.json` | Render graph definitions and reusable sub-pipelines. |
| `Cargo.toml` | Library package and workspace definition. |
| `demo/Cargo.toml` | Executable package and its windowing dependencies. |
| `log4rs.yaml` | Logging configuration. |

## Using the library

The native entry point is `rend_vk::renderer::make_renderer` in `src/renderer.rs`. It takes render dimensions, vsync/debug/validation flags, the required instance extensions, and a callback that creates the window-system surface; consult the function for its current signature. The library does not select or depend on a window system, so non-X11 clients can supply their own surface creation. It still requires a presentable surface and drives a swapchain; headless rendering is not supported.

After construction, a client typically:

1. Creates meshes and textures with `gen_mesh` / `gen_texture`, writes into their mapped buffers, and calls `queue_texture_for_uploading`.
2. Supplies per-frame data with `place_shader_resource` (for example `View`, `ViewRay`, `Frustum`, `DirLight`, and `Timing`).
3. Queues `RenderTask` values with `add_task_to_queue(task, parent_id)`. The task `kind` must match the `batch` declared by the pipeline pass.
4. Calls `render()` once per frame and `destroy()` during shutdown. The current API does not provide RAII cleanup, so explicit destruction is required.

For cascaded shadows, `cascadeViewProjs` must be finite and reversed to match the engine's reverse-Z convention, and the final cascade split must be an explicit maximum shadow distance. Queue shadow tasks once per cascade with the `parent_id` values declared in `shader/csm.json` and matching `StaticShadow.cascade_id` values.

## JNI/C ABI

`src/java_api.rs` exports the `Java_game_render_vulkan_RendVkApi_*` functions from the `cdylib`. They cover initialization, renderer creation, rendering, allocator statistics, mesh/texture lifecycle, sampler lookup, shader-resource placement, task submission, and metadata conversion. The source is authoritative for the current export list.

Structs crossing the boundary use `#[repr(C, packed(4))]`. The renderer handle is returned as a raw `u64`. Resource arrays are packed in `ResourceKind` order with the alignment reported by `resourceAlignOf`; the bitfield passed to `addTaskToQueue` identifies which resource kinds are present. See `src/java_api.rs` for the exact signatures and layouts.

There is currently no JNI destroy/free export: renderer pointers are process-scoped. This and the packed ABI require careful lifetime and layout handling in the JVM client.

## Debugging and validation

- Validation and debug behavior is controlled by the flags in `demo/src/main.rs` and the setup in `renderer::make_instance` / `renderer::make_device`, which enable debug utilities and shader debug output where supported.
- Loader-level validation can be requested with `VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation`; the launch configurations in `.vscode/launch.json` provide LLDB sessions.
- `log4rs.yaml` controls log levels and outputs.

## Development checks

```bash
cargo fmt --check
cargo check --workspace --all-targets
cargo tree -p rend-vk
```

No test targets are committed yet.

## Known limitations

- The demo follows `winit`'s X11 backend; Linux/X11 is its primary target. The library is window-system agnostic.
- Pipeline JSON and shaders are read during renderer construction. See `renderer::make_renderer` for the current initialization path.
- Resource IDs and descriptor pools have fixed capacities defined by constants in `src/renderer.rs` and `src/pipeline/descriptor.rs`; check those values before increasing scene size.
- The current JNI API does not expose a destroy/free operation for the renderer handle.
- Demo settings such as window size and feature flags are defined in `demo/src/main.rs`, not supplied as command-line options.
- Supported shader stages are limited to vertex, fragment, and geometry; ray-tracing, mesh, and compute shaders are not supported.

## AI disclaimer

This project began in 2022, before AI coding assistants became widely available. Since late 2026, AI tools have been used to assist with its development.

## License

Licensed under the Apache License, Version 2.0. See [LICENSE](LICENSE).

