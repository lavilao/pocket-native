# The fork: which upstream we track and how the 32-bit line is kept

`lavilao/pocket-native` is Pocket Native kept running on a 32-bit Android
device (the Redmi 9, `armeabi-v7a`). Everything Pocket Native ships comes
in whole; on top of it the fork keeps the 32-bit line, the update and DLC
import a 32-bit phone needs to play a game with its updates, and the driver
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
3. **Keep the app's request codes** in `scripts/android/java/io/github/pocketnative/Launcher.java`:
   `ADD_FOLDER`, `ADD_PACK`, `BUILD_FOLDER = 3`, `PICK_KEYS = 4`,
   `ADD_CIA = 5`. Upstream added `BUILD_FOLDER` and `PICK_KEYS`; `ADD_CIA`
   moved from 3 to 5 for them, and the two sides' `onActivityResult`
   branches both have to survive. This seam has broken silently before:
   the tree compiled as two halves, `javac` reported `'else' without 'if'`,
   and every Android build failed at the APK step.
4. **Check what upstream changed around the 32-bit code**, not only the
   hunks that conflicted: a renamed helper or a moved method can leave the
   32-bit caller compiling but wrong.

## The 32-bit line, file by file

| Area | Where | What it does |
|---|---|---|
| App build | `scripts/android/build.sh --32bit`, `scripts/android/inside.sh` (`armeabi-v7a` → `armv7-linux-androideabi`), `scripts/android/Containerfile`, `scripts/android/make_apk.sh` | builds and packages a 32-bit APK; armv7 links against API 29 so it runs on every device the app installs on, and the APK carries an armv7 C compiler (`kit/build-llvm.sh android32`) so a game can be built on the phone |
| App CI | `.github/workflows/ci-32bit.yml` | job `android-armv7`: cargo build, `llvm-strip`, `make_apk.sh … armeabi-v7a`, artifacts `pocket-native-32bit-apk` and `pocket-native-android-armv7`. Its own workflow so it finishes without waiting for the tests or the 64-bit build |
| Game build | `scripts/build.sh --32bit`, `scripts/build.ps1 -Bit32`, `scripts/batch-rebuild.*`, `scripts/container/inside.sh` (`BITS=32`), `scripts/container/Containerfile` | cross-compiles each game's `title.so` for armv7, with `arm-linux-gnueabihf` and the Python headers, and leaves the handheld's own program out because the app plays it; on the phone `android/src/builder.rs` does the same with the compiler the APK carries, one file at a time |
| Fastmem | `engine/core/src/memory/fastmem.rs`, `recompiler/abi/recomp.h`, `engine/core/src/memory/{mod,physical}.rs` | the view is the guest's whole 4 GiB on a 64-bit host and 1 GiB on a 32-bit one (`target_pointer_width`), reserved before ART fragments the address space; recompiled code masks each address into it (`UINTPTR_MAX == 0xFFFFFFFF`), which the guest never notices, everything it may touch lying below `0x40000000` |
| ROM and CIA reads | `engine/fs/`, `recompiler/src/rom.rs`, `engine/core/src/services/fs.rs` | headers, tables and file data are read on demand with `pread`/`read_at` at u64 offsets instead of mapping the file: a 32-bit host has no address space for a 1.4 GiB cartridge next to fastmem (`memmap2` is gone) |
| Android syscalls | `scripts/lint-syscalls.sh`, `frontend/src/readahead.rs` | Android's seccomp filter kills the process on a blocked raw syscall instead of returning an error, so raw syscalls stay behind `cfg(not(target_os = "android"))` (`gettid` is the one allowlisted); the read-ahead thread uses `nice(19)`, never `ioprio_set`. CI runs the lint |
| Shared ABI widths | `engine/core/src/kernel/svc.rs`, `engine/gpu/src/raster/gles/programs.rs` | values both ABIs share, such as `gettid` and the driver-crash mark, are stored as `i64` so a 32-bit build matches what a 64-bit one wrote |
| Update and DLC import | `engine/fs/src/{cia,lib,romfs}.rs`, `engine/core/src/{loader,services/fs,services/misc}.rs`, the app's `Launcher.java`, `docs/games.md` | a game's update CIAs and DLC are read beside the game; an update's own build is named after the update's title id (`0004000E…`), which `recompiler/src/rom.rs` sets |
| Mali and PowerVR workarounds | `engine/gpu/shaders/raster.frag`, `engine/gpu/src/raster/gles/` | shaders the phone drivers fail or crash on, and naming the program a driver crashed compiling, so the next start leaves it out |

`recompiler/` otherwise follows upstream as it stands, including the ABI it
defines. The two fork-side files there are `abi/recomp.h` (the 32-bit
mask) and `src/rom.rs` (the update's title id); anything else differing
from upstream in that folder is a merge mistake.

## After a merge

- Both workflows green, not one: `CI` (`test`, `android`) and `CI 32-bit`
  (`android-armv7`). The 32-bit job builds the whole test-signed APK, so a
  green library build alone says nothing.
- `android-armv7` failing at "make the APK" is the Java seam above, not
  the Rust side; the `cargo build` step before it having passed says the
  engine merged fine.
- `javac` from a platform's `android.jar` is enough to check that seam by
  hand: `javac -nowarn --release 11 -classpath <android.jar> -d classes
  $(find scripts/android/java -name '*.java')`. An old stub jar reporting
  `FLAG_MUTABLE` is the stub's fault, not the code's.
- A local build does not replace CI here: the fork's 32-bit artifacts are
  produced by `ci-32bit.yml`, so report the merge as verified by CI, with
  the job and the time, not by a compile that happened elsewhere.
