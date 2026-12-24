# Vulkan Renderer on PowerVR Rogue GE8320 (Redmi 9A)

Device: Redmi 9A (`M2006C3LG` / `dandelion_global`, `armeabi-v7a`, Android 11)
GPU / Driver: PowerVR Rogue GE8320, `PowerVR Rogue Vulkan Driver 1.13@5776728` (`driver id 7`)
Test title: Pokémon Ultra Sun (`00040000001B5000`, Pocket Native `0.7.1`)

## Driver capabilities and constraints

```
Caps {
  d24s8: true,
  push_descriptor: true,
  pipeline_library: false,
  fragment_stores: true,
  logic_op: true,
  clip_control: false,
  scaled: true,
  share: true,
  planes: true,
  buffers: true,
  budget: false,
}
```

- `VK_EXT_extended_dynamic_state` is not exposed.
- `VK_EXT_graphics_pipeline_library` is not exposed; PowerVR compiles shaders synchronously during `vkCreateGraphicsPipelines`, taking ~1.1 to 1.4 s per uncached pipeline.
- EGL lacks `EGL_ANDROID_native_fence_sync` and GL lacks external memory/semaphore extensions, so Vulkan screens fall back to CPU readback (`vk::read_later` -> `mirror`).
- `VkPipelineCache` cannot be safely shared across threads or read while the driver is compiling; reading it mid-compile stalls for seconds and can produce corrupted cache data.
- Compute shader writes to `rgba8` storage images (`imageStore`) used by display transfers and texture copies (`TRANSFER_SOURCE`, `FLAT_TRANSFER_SOURCE`, `COPY_COMPUTE_SOURCE`) fail to produce valid output on this PowerVR driver, leaving screens flat grey `(77, 77, 77)` / black while 3D rendering itself succeeds.

## Symptoms and root causes

Four distinct issues prevented Vulkan from working on PowerVR Rogue GE8320:

1. **Black screen from missing `VK_EXT_extended_dynamic_state` (`e3de1de`)**
   - Pipeline creation required `VK_EXT_extended_dynamic_state` for cull mode, front face, depth test/write/compare, stencil test/ops, and vertex binding strides.
   - Fix: drop `VK_EXT_extended_dynamic_state`, bake those states into `Baked`, bind vertex buffers with core `vkCmdBindVertexBuffers`, and bump `pipelines.txt` to version 2.

2. **Multi-second stalls and pipeline cache corruption (`47996c0`, `7351fe7`, `24269ab`)**
   - Without `pipeline_library`, every state combination compiled shaders from scratch (~1.2 s each) on every launch.
   - Sharing one `VkPipelineCache` across warming threads violated host synchronization, and reading the cache while PowerVR was still compiling stalled and yielded broken cached pipelines.
   - Fix: persist a device/driver-keyed `.vk-cache` on disk (`CACHE_FORMAT = "vk-cache 2"`), give warming threads private unmerged caches, log pipelines slower than 100 ms, and save the main cache only after `vkDeviceWaitIdle` once no new pipeline has been created for 5 seconds (or after pre-game warmup finishes).

3. **Mid-gameplay black freezes while audio kept playing (`1ed2c28`)**
   - Commit `e3de1de` also baked stencil reference, compare mask, and write mask into `StencilState`.
   - Pokémon Ultra Sun varies the stencil reference across animation frames, triggering a fresh ~1.2 s PowerVR pipeline compile for every value (e.g. 19 redundant variants out of 105 logged pipelines).
   - Fix: keep `VK_DYNAMIC_STATE_STENCIL_REFERENCE`, `VK_DYNAMIC_STATE_STENCIL_COMPARE_MASK`, and `VK_DYNAMIC_STATE_STENCIL_WRITE_MASK` dynamic (all core Vulkan 1.0) and update them via `vkCmdSetStencil*` when changed (`Cache.stencil_values`). `make_kept` stays backward compatible with both 8-char (new) and 14-char (legacy) stencil fields.

4. **Grey/black broken screen output despite 30 fps / 100% speed (`f680fde`)**
   - Even after pipelines cached in 4.0 s and gameplay ran at 100% speed (30 fps, 150 top pictures / 5 s, 450 transfers / 5 s), screenshots showed the top screen filled with solid grey `(77, 77, 77)` and a black lower-right quadrant, and the bottom screen completely black.
   - Enabling `ZAKURO_VK_PAINT=1` immediately restored full, clean rendering of both top and bottom screens at 30 to 31 fps (100% speed).
   - Cause: on PowerVR Rogue GE8320, the compute-shader path (`imageLoad`/`imageStore` on `rgba8` storage images in `VkExec::dispatch`) breaks display transfers and copies, whereas the graphics render-pass path (`VkExec::draw_copy`, already used for Mali `driver id 9` and `driver id 20`) samples via `texelFetch` and writes through a color attachment render pass, which works natively on PowerVR's tile-based architecture.
   - Fix: enable `Device.paints` automatically for PowerVR (`driver.contains("(driver id 7)")`) alongside Mali (`driver id 20` and `driver id 9`) in `engine/gpu/src/raster/vulkan.rs`.

## Verification

- Tested on Redmi 9A with CI 32-bit build of `f680fde` (`pocket-native-32bit.apk`) without any `env.txt` overrides.
- Pre-game pipeline warmup with warm `.vk-cache` (34 MiB): 192 pipelines in 4.0 s.
- In-game Pokémon Ultra Sun (`FieldRo`, overworld and Rotom map bottom screen): both screens render cleanly at 100% speed (30 to 31 fps) with no black/grey screen corruption.
- Merged `vulkan-no-extended-dynamic-state` fast-forward into `master` (`7bc3ca1..f680fde`).
