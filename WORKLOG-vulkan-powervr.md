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

## Current status: scene-transition stalls remain (2026-12-29)

The measurements below use the APK from commit `e060cc2`, Actions run
`52442938361`, installed over the existing test app without clearing data.
They supersede the old 192-pipeline/4-second result as evidence for this build.

- First launch with the new per-title cache: shader preparation took 5.9 s;
  406 saved pipeline recipes were deferred. By the time the user had entered
  the school, 113 slow pipeline creations totalled 128.199 s (maximum 1.454 s).
  The driver cache had saved 35,430 KiB. Speed fell to 7–14% in some samples,
  then returned to 100% after compilation. No allocation failure was logged.
- Second launch: the driver accepted the 35,430 KiB cache. At the time the
  log was archived, 45 slow creations had already totalled 47.151 s, with a
  maximum of 1.400 s. This is a partial recording, not a complete repeat of
  the first route. Loading a cache did not remove the stalls.
- Both sessions explicitly logged `drawing through Vulkan` and automatic
  inline alpha activation. The generic OpenGL ES loader line describes the
  presentation layer, not proof of a renderer fallback.

On-demand replay has moved work out of startup and into first draws; it is not
an established stutter fix. The old logs contain durations but no per-pipeline
identity, so they cannot establish which exact source/state combinations
recompiled across these sessions.

The next diagnostic build logs a stable source/state `id`, manifest `recipe`,
vertex/fragment source hashes, whether the recipe was already `recorded`, and
whether an equivalent pipeline was created earlier in the process (`repeat`).
These are application observations, **not driver-cache hit feedback**. The
on-disk recipe format, cache filename, shader generation and inline alpha
workaround are unchanged. PowerVR's eager comparison mode now also skips dummy
pipelines built into disposable caches; it replays only the real saved recipes.

Compare archived logs with:

```sh
python3 scripts/android/pipeline-report.py first/log.txt second/log.txt
python3 scripts/android/test_pipeline_report.py
```

Keep the same title, driver switches and route for comparisons. Archive
`log.txt`, `pipelines.txt` and `shaders.txt` before restarting. Do not clear
shader caches or use `device.sh fresh`. A successful install or a 100% menu
speed sample does not validate scene transitions or on-device game compilation.

## MH4U cutscene blur: GAS compatibility fallback (2026-12-29)

The user reports blur throughout in-game cutscenes with both GLES and Vulkan.
Related reports: [4u-native #32](https://github.com/khorne-hub/4u-native/issues/32)
and [Azahar #765](https://github.com/azahar-emu/azahar/issues/765). These reports
distinguish cutscene blur from colored-bar/driver artifacts; the GAS fix is
not evidence that the latter are solved.
The archived MH4U manifest (`0004000000126300`) contains a GAS-mode shader
(mode 7 in register `0x0E0`). The frontend leaves `slider_3d` at its default
zero; the logs do not identify a stereoscopic-mode change or a shader error.

Following the behavior described in Azahar PRs
[#1525](https://github.com/azahar-emu/azahar/pull/1525) and
[#2165](https://github.com/azahar-emu/azahar/pull/2165), the shared fragment
shader now outputs transparent black and returns for GAS, rather than running
the ordinary texture combiners. It defines fragment depth on that path when
required. This is not full GAS emulation: smoke/steam effects may be absent.
Normal fog (mode 5), non-GAS alpha testing and automatic inline alpha remain.
Source-based cache keys change naturally; no cache deletion is required.

CI checks specialized and generic shaders, fog/GAS/off modes and depth-output
variants, including Vulkan SPIR-V translation with inline alpha applied.
CI run [`52587961802`](https://github.com/lavilao/pocket-native/actions/runs/52587961802)
passed, including the GAS shader/SPIR-V test. APK
`722b025` was installed with `adb install -r` on the Redmi 9A (ARMv7,
PowerVR GE8320); APK ZIP/ELF checks and the embedded GAS source were verified.
The runtime log explicitly reports `drawing through Vulkan`. The user then
confirmed that the visual problem was resolved ("funcionó!!"). Title settings
remain byte-identical to the pre-install backup; saves/caches were not cleared.
Logs/settings were archived under `/tmp/pocket-mh4u-gas-722b025/` on the test
host (temporary evidence, not a permanent download location). The durable
artifact identifiers are:

- Actions artifact `pocket-native-32bit-apk`, ID `18172639846`, from the run above.
- APK `pocket-native-32bit.apk`, built from `722b025`.
- APK SHA-256: `50d5ec9bcd3781975fcc042bd29016c10fe0cfc10783fb5acdfb9d3233ee36ab`.

This is user-confirmed Vulkan validation, not a measured performance gain or
an independent OpenGL visual test; the latter is still pending. Preserve this
fix using the [merge checklist and regression procedure](docs/FORK.md#mh4u-cutscene-blur-gas-fallback),
not by relying on temporary logs or this conversation.

## Historical verification (`f680fde`)

- Tested on Redmi 9A with CI 32-bit build of `f680fde` (`pocket-native-32bit.apk`) without any `env.txt` overrides.
- Pre-game pipeline warmup with warm `.vk-cache` (34 MiB): 192 pipelines in 4.0 s.
- In-game Pokémon Ultra Sun (`FieldRo`, overworld and Rotom map bottom screen): both screens render cleanly at 100% speed (30 to 31 fps) with no black/grey screen corruption.
- Merged `vulkan-no-extended-dynamic-state` fast-forward into `master` (`7bc3ca1..f680fde`).
