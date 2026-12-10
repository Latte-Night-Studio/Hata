# Spike: the frame view in WGPUI

Question: should Hata's editor leave Zed's GPUI (3D drawn offscreen, read back, shown as an
image) for WGPUI (a GPUI-shaped fork on wgpu + winit whose `WgpuSurface` lets the renderer draw
straight into a texture the window composites, on the window's own wgpu device)?

The spike compiles `hata-render`'s own sources against WGPUI's wgpu 30 (`build.rs` drops the
one line wgpu 30 lacks) and draws into a `WgpuSurface` with `Renderer::with_device` /
`draw_into`. Build outside the workspace:

```sh
cd spikes/wgpui-view && cargo build
hata-spike-wgpui [project.json] [--bench FRAMES] [--blocks N]
```

## Measured 2026-12-10

Linux, GTX 1060 (Vulkan), virtual KWin at 60 Hz, 1280×800 windows, debug builds of Hata's code
(dependencies at opt-level 2), 300 frames with the camera turning every frame. Interval: frame
to frame, the whole window. Draw: the 3D frame, GPU work waited for; for GPUI it includes the
readback.

| UI | scene | interval median / p95, ms | 3D draw median / p95, ms |
| --- | --- | --- | --- |
| GPUI 0.3 | 10 modules | 16.66 / 17.83 | 2.84 / 4.63 |
| GPUI 0.3 | 100 000 blocks | 16.69 / 17.57 | 2.84 / 3.98 |
| WGPUI 0.4.1 | 10 modules | 16.55 / 17.81 | 0.86 / 1.51 |
| WGPUI 0.4.1 | 100 000 blocks | 16.55 / 17.87 | 1.70 / 2.89 |

Both hold 60 fps here; WGPUI's 3D costs a half to a third, with no copy through the CPU. Not
measured: GPUI's own upload of the image (inside its frame), HiDPI sizes.

Windows 11, Radeon Vega 8 (Vulkan), same benchmark: GPUI held 16.66 / 17.86 ms intervals with
a 7.52 ms 3D frame (readback included). The WGPUI spike drew correctly but **did not animate**:
`request_animation_frame` gave no steady stream of frames (the camera barely turned in 12 s), so
no timing could be taken. Not investigated; it decides nothing until it is understood.

Found on the way: WGPUI composites surfaces as stored bytes into a non-sRGB swapchain, so an
sRGB surface came out too dark; the renderer now encodes sRGB itself for such targets.
