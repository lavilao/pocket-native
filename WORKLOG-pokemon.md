# Pokémon Ultra Sun on Redmi 9A

## 2026-12-24

- Vulkan renderer fixed on PowerVR Rogue GE8320 (`1.13@5776728`, `driver id 7`) and merged into `master` (`e3de1de..f680fde`). See `WORKLOG-vulkan-powervr.md` for full details.
- Summary of fixes:
  - Dropped `VK_EXT_extended_dynamic_state` (`e3de1de`), keeping core Vulkan 1.0 dynamic states including stencil reference/compare mask/write mask (`1ed2c28`) so per-frame stencil reference changes no longer trigger ~1.2 s PowerVR pipeline compiles and black freezes.
  - Added on-disk `VkPipelineCache` saved only when idle (`47996c0`, `7351fe7`, `24269ab`), cutting subsequent startup warmup to ~4 s.
  - Enabled graphics render-pass copies/transfers (`Device.paints`) for PowerVR (`driver id 7`, `f680fde`), fixing the compute storage-image transfer bug that left screens grey/black. Both screens now render cleanly at 100% speed (30 fps).

## 2026-12-03

- A CI build (`ultra-sun-powervr-bias`) added texture probes: `ZAKURO_PVR_TEXTURE` rewrites the fetches (`no-bias` two-argument `texture()`, `literal-bias` a constant bias, `lod-zero` `textureLod` at 0), and `ZAKURO_FS_DEBUG=sample` draws every program with a one-sampler fragment (`out_color = texture(texture0, uv)`) over the game's own vertex stage.
- The unpatched program crashed as before, 13 s in, at `libusc.so+0x16e24c`. `no-bias` ran 18 s at 100% speed past the language screen and then crashed on a fingerprint the earlier runs never hit: the LOD bias is not the trigger, and more than one program crashes this compiler.
- `ZAKURO_FS_DEBUG=sample` did not crash at all: 75 programs compiled, 30 fps, deep into the game with the sound whole, the picture broken (each draw its unit-0 texture alone, no combiners). A single texture fetch compiles fine on UniFlex; the crash needs the fetch together with the rest of the big fragment stage.
- `ZAKURO_GENERIC_SHADERS=1` and its unrolled stages crashed too, as did `ZAKURO_NO_IN_PLACE=1` and `ZAKURO_NO_ETC1A4=1`; `ZAKURO_FAST_OFF=half` (highp) went 223 programs and then crashed on one more. The probe build then took the stage apart: `one-fetch`, exactly one live sampler in the big fragment, still crashed, so it is not how many fetches there are.
- **`ZAKURO_FS_DEBUG=no-discard` does not crash.** It removes only the alpha test's `discard`, leaving everything else: 55 programs, 30 fps, the save loaded and gameplay ran. The alpha test's `discard` is what UniFlex dies on.
- `if-compare` crashed too, so the `switch` is not it: the `discard` is. **`discard-inline` works perfectly** — the same test with the comparison written out (`color.a < reference.x`) instead of `compare()`'s call and switch — transparency and all.
- The fix is now automatic, but gated per game: the inline form is used when the renderer is the PowerVR Rogue GE8320 `1.13@5776728` **and** the game's folder is one known to hit it, Ultra Sun's `00040000001B5000` and Rune Factory 4's `0004000000766600` so far. Every other title on the same driver, and every other device, keeps the program it had. The probes stay as `ZAKURO_FS_DEBUG` / `ZAKURO_PVR_TEXTURE` and as the game list's Switches.
- The game list now has a **Switches** button by each game: the fragment probe and texture fetch as radios, the rest as boxes, and a free KEY=VALUE field, written to the game's `data/launcher-env.txt` when it starts. The hand-written `data/env.txt` still wins where both name one.

## 2026-12-02

- Reproduced the black screen on Pocket Native 0.6.5 (armeabi-v7a). The SD-card install completed emulated frames without producing either screen image.
- With an internal-storage test copy, Android tombstones showed a SIGSEGV in the PowerVR GE8320 compiler (`libusc.so+0x16e24c`) during drawing. The recompiled ARM guest kept running before that crash.
- The existing shader crash list let the internal copy reach language selection after multiple launches. The `stand-in` setting still led to software draws and about 2–3 FPS at that menu. The real-time GPU setting did not improve it.
- An earlier crashed test left an empty save archive in the internal copy. A fresh test archive produced `/main` and opened it successfully on relaunch. The SD-card install had no save archive at the time of inspection.
- The internal copy matches the trimmed build ROM byte for byte (`05420694…`). The SD ROM differs (`2d8eab2f…`), including three of the 102 blocks recorded during startup. The copies have identical shared fonts.
- Disabling background shader compilation still caused the same `libusc.so` crash after the internal copy reached language selection. The test used an empty crash list and a separate program cache.
- Separating shader stages also crashed during drawing. The existing trivial-fragment diagnostic held 30–31 FPS at full emulation speed, but discarded all textured materials. This points to fragment shader compilation and the software fallback as the crash and performance bottlenecks.
- GLES now omits samples from disabled PICA samplers in the affected GE8320 driver’s specialized fragment source. USB file transfer can write to the SD game folder even though ADB cannot; the verified ROM is being staged alongside the original.
- GLES now keeps the vertex translation when a linked program fails. Other programs sharing that vertex shader can still shade on the GPU instead of falling back to the CPU.
- The ARMv7 release library built with the Android API 29 sysroot. The host GLES suite reported 119 passes, two failures, and three skips; the same two tests failed on the unchanged baseline (`separable_stages_put_together_validate` and `a_projected_texture_divides_by_set_0s_w`).
- Direct MTP upload of the full ROM timed out. The replacement is being copied by the phone to the SD card’s Download folder. A test file confirmed that MTP can then move it into the app folder without retransmitting it.
- The first patched APK still crashed at language selection with only one active sample, `texture(texture0, st0, bias0)`. The next shader revision uses explicit gradients scaled by the same LOD bias on this driver.
- Explicit gradients, turning off ETC1/ETC1A4, turning off shader reuse, and turning off indexed draw ranges each reproduced the same crash. The unsuccessful shader rewrites were removed. The fix that retains vertex translations remains.
- The resumed SD copy had the expected length but failed checksum verification and differed byte-for-byte from the internal ROM. It is still staged outside the install; the original SD ROM has not been replaced.
- A cold run with CPU vertex shading, prewarm disabled, and synchronous shaders still crashed in `libusc.so`. Setting `EnableDeferredShaderRecompile=0` in the game’s `powervr.ini` did not prevent the crash either.
- Rewriting mismatched blocks in the staging copy returned `fsync: I/O error`. The original SD install was left untouched. Use internal storage for further testing with the verified game.
