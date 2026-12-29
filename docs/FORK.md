# The fork: which upstream we track and how the 32-bit line is kept

`lavilao/pocket-native` is Pocket Native kept running on a 32-bit Android
device (the Redmi 9A, `armeabi-v7a`). Everything Pocket Native ships comes
in whole; on top of it the fork keeps 32-bit support and the driver
workarounds that keep Mali and PowerVR from dropping the app. This file is
the rule for the next upstream merge: read it before touching `master`.

## The upstream we track

| What | Where | How it comes in |
|---|---|---|
| Pocket Native | <https://github.com/whovian64/pocket-native>, branch `master` (git remote `upstream`) | merged whole into this fork's `master` |
| Zakuro, the engine | <https://github.com/fearkov/zakuro> (git remote `zakuro`) | only as Pocket Native carries it |
| 3dsrecomp, the recompiler | <https://github.com/fearkov/3dsrecomp> (git remote `3dsrecomp`) | only as Pocket Native carries it |

Pocket Native's `master` is the one upstream. Zakuro and 3dsrecomp are
read for reference only: their newer work arrives here when Pocket Native
takes it, with the rest of a release, not before.

**Do not track Zakuro directly.** A line that did (`8006942` onwards,
including `UPSTREAM.md` saying "zakuro is the upstream", a Vulkan
presenter and cheat-file import) was dropped in full; it did not improve
things and it cost the fork its merge base. Commits from that line are not
to be resurrected, and a policy that renames the upstream back to Zakuro
does not get written again.

## How the two lines meet

`master` is the 32-bit line. Upstream comes in as a merge commit on top of
it, and the merge is the only way upstream lands:

```bash
git fetch upstream
git merge --no-ff upstream/master   # first parent: the fork, second: upstream
```

- The first parent stays the fork's own history, the second is
  `upstream/master`, so everything upstream ships is in the tree and the
  32-bit work stays on the first-parent line.
- Never reset `master` to upstream, never rebase the fork's commits onto
  it, and never squash upstream into a fork commit. A release merge is one
  commit and is verified as it is.
- `master` is force-pushed only to take back a wrong line (as when
  `8006942` onwards was removed). An ordinary upstream update is a merge
  and needs no rewrite.
- Rewriting anyway: keep the old tip on a branch or tag until both CI
  workflows are green on the new one, so the tree can be recovered.

## Resolving a conflicted merge

1. **Take upstream's side of the file first.** Its fixes and refactors are
   what the merge is for.
2. **Put the 32-bit bits back**, the ones listed below that upstream does
   not have. That is the whole delta; if a conflict is not about one of
   them, upstream's version stands.
3. **Follow upstream for updates and DLC.** The build picker and update
   discovery landed upstream (`fff86a1`, `afc5975`). Do not reapply a
   parallel fork implementation or reserve its old request codes.
4. **Check what upstream changed around the 32-bit code**, not only the
   hunks that conflicted: a renamed helper or a moved method can leave the
   32-bit caller compiling but wrong.
5. **Keep shared rendering fixes too.** MH4U's GAS fallback (`722b025`)
   is not ARMv7-only or PowerVR-only. If upstream replaces the shader
   generator, carry the behavior and regression test into the replacement,
   unless a tested GAS implementation supersedes it. See [MH4U below](#mh4u-cutscene-blur-gas-fallback).

## The 32-bit line, file by file

| Area | Where | What it does |
|---|---|---|
| App build | `scripts/android/build.sh --32bit`, `scripts/android/inside.sh` (`armeabi-v7a` → `armv7-linux-androideabi`), `scripts/android/Containerfile`, `scripts/android/make_apk.sh` | builds and packages a 32-bit APK; armv7 links against API 29 so it runs on every device the app installs on |
| App CI | `.github/workflows/ci-32bit.yml` | job `android-armv7`: cargo build, `llvm-strip`, `ABI=armeabi-v7a bash scripts/android/make_apk.sh …`, artifacts `pocket-native-32bit-apk` and `pocket-native-android-armv7`. Its own workflow so it finishes without waiting for the tests or the 64-bit build |
| Game build | `scripts/build.sh --32bit`, `scripts/build.ps1 -Bit32`, `scripts/batch-rebuild.*`, `scripts/container/inside.sh` (`BITS=32`), `scripts/container/Containerfile` | cross-compiles each game's `title.so` for armv7, with `arm-linux-gnueabihf` and the Python headers, and leaves the handheld's own program out because the app plays it |
| Fastmem | `engine/core/src/memory/fastmem.rs`, `recompiler/abi/recomp.h`, `engine/core/src/memory/{mod,physical}.rs` | the view is the guest's whole 4 GiB on a 64-bit host and 1 GiB on a 32-bit one (`target_pointer_width`), reserved before ART fragments the address space; recompiled code masks each address into it (`UINTPTR_MAX == 0xFFFFFFFF`), which the guest never notices, everything it may touch lying below `0x40000000` |
| ROM and CIA reads | `engine/fs/`, `recompiler/src/rom.rs`, `engine/core/src/services/fs.rs` | headers, tables and file data are read on demand with `pread`/`read_at` at u64 offsets instead of mapping the file: a 32-bit host has no address space for a 1.4 GiB cartridge next to fastmem (`memmap2` is gone) |
| Android syscalls | `scripts/lint-syscalls.sh`, `frontend/src/readahead.rs` | Android's seccomp filter kills the process on a blocked raw syscall instead of returning an error, so raw syscalls stay behind `cfg(not(target_os = "android"))` (`gettid` is the one allowlisted); the read-ahead thread uses `nice(19)`, never `ioprio_set`. CI runs the lint |
| Shared ABI widths | `engine/core/src/kernel/svc.rs`, `engine/gpu/src/raster/gles/programs.rs` | values both ABIs share, such as `gettid` and the driver-crash mark, are stored as `i64` so a 32-bit build matches what a 64-bit one wrote |
| Mali and PowerVR workarounds | `engine/gpu/shaders/raster.frag`, `engine/gpu/src/raster/gles/` | shaders the phone drivers fail or crash on, and naming the program a driver crashed compiling, so the next start leaves it out |
| MH4U GAS compatibility | `engine/gpu/shaders/raster.frag`, `engine/gpu/src/raster/gles/sources.rs` (`722b025`) | transparent output for unimplemented GAS (mode 7), shared by GLES and Vulkan; preserves normal fog and inline alpha; not full GAS emulation |

## Fork acceptance checklist — keep across every integration

Use this list **before** resolving conflicts and **after** any merge or history
rewrite. The merge policy above still applies. Preserve behavior, not old
paths. A green ARMv7 library build is not evidence the launcher, compiler,
cache or driver workarounds still work. Mark missing features explicitly;
do not delete an item because upstream moved or replaced its implementation.

- [ ] **APK and game builds are separate requirements.** Keep both desktop
  build variants and batch rebuilds (`df56bc2`, `bb9acfc`), the independent
  ARMv7 APK job and reusable test signing key (`d1f761b`, `8950e0f`). Check
  that an upgrade preserves data and can restore bundled game code
  after a reinstall (`098e704`).
- [ ] **Build on the phone** (`7ffa703`, `5af2d32` on `origin/armv7-32bit-build`).
  Keep the ARMv7 LLVM driver, resource headers, compiler-rt and checksum in
  the signed APK. On a low-RAM A53 phone offer **Build anyway**, one job,
  C output, Android API 29 softfp, 32-bit system linker, fastmem and a
  self-contained ELF32 ARM `title.so`. Test Build, rebuild,
  then Play. ARM64 must retain its own compiler, assembly and job policy.
  Keep the fork changes in `recompiler/src/{phone,compile}.rs` as well as
  the ABI mask. Never restore the old two-file allowlist.
- [ ] **Memory and faults** (`6f216c0`, `57c6ea3`, `b634c20`, `fb96eac`):
  reserve early, retain/adopt the same view, mask ordinary, SWP and STREX
  accesses, bound map/unmap and use overflow-safe fault offsets. Check the
  reservation log and actual recompiled execution, plus anonymous-memory
  fallback and `ZAKURO_NO_FASTMEM=1`. Load a >1 GiB game and exercise reads
  across 4 GiB without whole-ROM mmap (`b3efe17`). Keep Android-safe
  read-ahead and `POCKET_NO_READAHEAD` (`d97fcdb`).
- [ ] **Vulkan on 32-bit system drivers** (`e3de1de`, `1ed2c28`): no
  requirement for extended dynamic state or graphics pipeline libraries.
  Bake raster/depth/stencil ops and strides; use core vertex binding and
  dynamic stencil references/masks. Check old and new stencil records.
  Never require ARM64 Turnip/adrenotools on ARMv7. This does not imply
  every Vulkan 1.0 implementation supports the renderer.
- [ ] **PowerVR GE8320 / Redmi 9A** (`f680fde`): driver ID 7 must paint
  copies and display transfers, not use broken storage-image writes. Check
  both screens visibly in Ultra Sun, not just the FPS counter. Keep Mali
  paint paths, CPU readback when interop is unavailable and GLES fallback.
  See [device findings](../WORKLOG-vulkan-powervr.md).
- [ ] **Shader caches** (`47996c0`, `7351fe7`, `24269ab`): retain per-title
  manifests, cached SPIR-V, device/driver-specific disk cache, private
  warming caches, idle-only atomic saves and slow-pipeline logging. Never
  read a cache during compilation or share it across warming threads.
  Run the two-launch test below.
- [ ] **GLES and diagnostics** (`31bca6e`, `b35ebf0`, `a0d696c`, `06e84f5`,
  `b8fcf3c`, `c3c1ec8`, `17d01d3`, `06a1acb`): retain the correct table
  bounds, simplified stand-in, inactive sample removal, GPU vertex path,
  driver-crash markers and per-program fallback. Verify inline alpha discard
  for Ultra Sun, Rune Factory 4 and Tomodachi Life under `saves/<id>`.
  Keep per-game fragment probes, fetch and alpha switches (`0ec2d9e`,
  `4b5a4c6`), with hand-written `env.txt` overriding `launcher-env.txt`.
  Verify **Settings for this game → Driver switches**: change the startup
  toggle, select Inline alpha test, add a custom variable, restart the app,
  and reset. Check a second title is unaffected. Test **Original** vs
  **Automatic** on GLES before retiring a driver fix; Vulkan results do not
  establish what UniFlex compiles. Preserve logcat/file logs, ARM PC/LR and
  thread IDs (`9b6654d`, `7bc3ca1`).
- [ ] **MH4U cutscene blur** (`722b025`, title `0004000000126300`):
  preserve the transparent GAS fallback in both backends, including generic
  shaders and required depth output. Keep normal fog (mode 5), non-GAS
  rendering and inline alpha intact. Run
  `gas_fallback_is_transparent_and_keeps_inline_alpha` and visually check an
  affected cutscene on GLES and Vulkan. Do not retire the fix on a green
  build alone. [Behavior and validation status](#mh4u-cutscene-blur-gas-fallback).
- [ ] **Saves and Mii resources** (`1681a63`, `de8826c`, `672cd92`): check
  save-only export to Downloads separately from full game export (dedicated
  action still needs verification), and Mii Maker `CFL_Res.dat` discovery
  from app files and Download. Check shared font relocation and glyphs.

### MH4U cutscene blur: GAS fallback

**Preserve behavior from `722b025`, not necessarily its file layout.** MH4U
looked correct during gameplay but blurred the whole scene in some in-game
presentations/cutscenes, with both OpenGL ES and Vulkan. This was separate
from Pokémon's pipeline-compilation stalls and the PowerVR inline-alpha
compiler workaround. No evidence showed the stereoscopic slider activating:
the frontend leaves `slider_3d` at zero. Do not disable inline alpha or change
resolution/precision settings to replace this fix.

MH4U's saved shader manifest contained a GAS draw: mode 7 in the low three
bits of register `0x0E0`. The shared fragment shader handled ordinary fog
(mode 5) but let GAS run through the ordinary combiners. The compatibility
fallback follows the behavior described in
[Azahar #1525](https://github.com/azahar-emu/azahar/pull/1525) and
[#2165](https://github.com/azahar-emu/azahar/pull/2165): **write transparent
black, not `discard`**, and return before texture/combiners/alpha processing.
If the shader writes `gl_FragDepth`, assign `fragment_depth()` on this path too.
The existing alpha test remains unchanged for non-GAS fragments.

- `fragment_source()` enables `WITH_GAS` for specialized mode 7 and for all
  generic shaders. Generic shaders read `misc.x` at runtime; specialized
  shaders use `UPDATE` (`constants[24]`). Do not test only the latter.
- The source is shared by GLES and Vulkan/SPIR-V. This is not a device
  blacklist or a title-specific graphics setting; do not restrict it to
  ARMv7 or GE8320 during a refactor.
- GAS itself remains unimplemented. Smoke/steam or related effects can be
  missing. A full upstream implementation may replace this fallback after
  visual regression checks, not merely because it compiles.
- Source-derived cache keys select the changed shaders automatically. Keep
  saves, manifests and driver caches; **do not use `device.sh fresh`**.

Run the regression checks after a merge:

```sh
cargo test --locked -p zakuro-gpu --features gles,vulkan --lib -- \
  gas_fallback_is_transparent_and_keeps_inline_alpha \
  inline_alpha_keeps_the_comparison_and_dynamic_test
```

The GAS test covers modes 0/5/7, specialized/generic shaders and depth output
on/off (12 variants), applies the inline-alpha transformation and translates
to Vulkan SPIR-V. `ci-32bit.yml` runs it on the host before building the APK.
It checks generation/translation, not the visual result on a physical GPU.

**Validated on 2026-12-29:**
[ARMv7 CI run 52587961802](https://github.com/lavilao/pocket-native/actions/runs/52587961802)
passed. The `722b025` APK was installed with `adb install -r` on Redmi 9A,
Android 11, ARMv7, PowerVR GE8320. Runtime logs confirm Vulkan; the user
confirmed the visual fix ("funcionó!!"). Title settings were byte-identical
to the pre-install backup. **OpenGL visual validation remains pending**;
shared code and successful SPIR-V tests are not a substitute for that check.
No performance improvement was measured or claimed.

For the next device check, back up the current logs/settings, verify Pocket
Native is foreground before each ADB input, and replay the same affected
cutscene with each backend. Record APK commit, backend, driver, settings and
visual outcome separately. Do not overwrite saves to manufacture a test case.
See [the device worklog](../WORKLOG-vulkan-powervr.md#mh4u-cutscene-blur-gas-compatibility-fallback-2026-12-29)
for artifact identification and the original report links.

### ARMv7 compiler release

`build-llvm-armv7.yml` publishes a GitHub prerelease on `master`, keyed by
NDK r27c and the hash of `kit/build-llvm.sh` and `kit/llvm/*.patch`. The
32-bit workflow calls it before packaging. An existing release skips the
compiler build, even if Actions evicts its caches. A missing release reuses
an exact compiler cache or builds from source. To prepare a missing release
manually, run **ARMv7 LLVM release** on `master`. Never replace a published
archive in place; change the compiler inputs to create a new revision.

The APK job downloads the matching archive and verifies its SHA-256 sidecar.
Pull requests and other branches only consume published compilers; a change
to compiler inputs needs its release on `master` before that APK can build.
For the initial migration only, **CI 32-bit** accepts `wait_for_run` to wait
for an older run to finish saving its compiler cache. Normally leave it blank.

### ARMv7 build and two-launch test

From the repo root, with NDK r27c (`ANDROID_NDK`), CMake, Ninja, a host C++
compiler and zstd, run:

```sh
bash kit/build-llvm.sh toolchain android32
bash scripts/android/build.sh --32bit --test
bash scripts/android/check-armv7.sh build/pocket-native-32bit-test.apk
```

The APK check inspects both ELF headers and cross-links a sample against
packaged headers and compiler-rt. It does **not** run the phone compiler.

Play the same scene twice with the same APK, driver and settings, exiting
normally. Compare time to first frame, slow pipeline count, and stalls in
the same scene. Look for saved then loaded KiB in `saves/<id>/log.txt`.
The manifest is a list of recipes, not live Vulkan objects. On 32-bit
PowerVR the default is on-demand replay even on a cold cache. Each title
starts its own cache instead of loading the old shared blob. For comparison,
turn on **Driver switches → Prepare all pipelines at launch**. Turn it off
to return to on-demand mode. Report both launch time and first-use
stutter: moving work to the first draw is not a measured FPS improvement.

## After a merge

- Both workflows green, not one: `CI` (`test`, `android`) and `CI 32-bit`
  (`android-armv7`). The 32-bit job builds the whole test-signed APK, so a
  green library build alone says nothing.
- If the APK step fails, inspect Java, assets and signing separately.
  A successful Rust build does not verify those steps.
- `javac` from a platform's `android.jar` is enough to check that seam by
  hand: `javac -nowarn --release 11 -classpath <android.jar> -d classes
  $(find android/app/java -name '*.java')`. An old stub jar reporting
  `FLAG_MUTABLE` is the stub's fault, not the code's.
- A local build does not replace CI here: the fork's 32-bit artifacts are
  produced by `ci-32bit.yml`, so report the merge as verified by CI, with
  the job and the time, not by a compile that happened elsewhere.
