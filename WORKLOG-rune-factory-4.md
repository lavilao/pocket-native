# Rune Factory 4 on Redmi 9A

Rune Factory 4, title `0004000000766600`, Pocket Native 0.6.5 (armeabi-v7a),
Redmi 9A, Android 11, PowerVR Rogue GE8320 `1.13@5776728`, recompiled code
from `0004000000766600.so`. Settings: fast mode on, `trust_meshes` and
`trust_textures` off (otherwise severe artefacts), frame skip 3.

## 2026-12-03

### What the logs show

- Two runs, both with the fragment probe `ZAKURO_FS_DEBUG=discard-inline`
  (the fix that compiles the alpha test on this driver).
- After `17d01d3` the special case no longer sends RF4's one known program
  to the CPU: there is no `the GPU could not shade ... the CPU draws it`
  line, and the runs reach 35 compiled programs.
- Frame rate in the scenes is 10 to 18 fps. After about 30 seconds in the
  scene after the cutscene:

  ```
  fatal signal Segmentation fault in the game thread reading or writing 0x7ca162bb,
    at 0x770089a0 0004000000766600.so+0x4e59a0,
    called from 0x7750b4e7 0004000000766600.so+0x9e84e7
  ```

  The offset is always the same (`+0x4e59a0`, caller `+0x9e84e7`); the fault
  address varies slightly (`0x7ca162bb`, `0x7ca33cbb`), always in the app
  heap: view `0x79626000` + about `0x033F0000`.
- **That SIGSEGV is not the death of the process.** `fps=` lines follow it
  (13, 9) and, in the earlier runs, the process died about 10 seconds later
  with:

  ```
  fatal signal Aborted in the Jit thread pool thread, at libc.so+0x62d00 abort
  ```

  and nothing else in logcat (no `FORTIFY` line at that moment). In the
  latest run the process just hung: 2 fps reported, frozen picture, no
  audio, no further `speed` line.
- The SIGSEGV is the **fastmem page-fill**: `fastmem` reserves a 1 GiB view
  and its SIGSEGV handler maps a zero page for a guest access to an unmapped
  page. `crash::watch` is installed after `fastmem::install` (the early
  reservation installs first in `android_main`), so the crash logger sees
  the fault, writes it, restores the fastmem handler and the instruction
  re-runs. The game continues on the zero-filled page.
- So the visible freeze is after a guest read of a page that the emulator
  never mapped for that access. The guest address is in the app heap, and
  the pointer is odd (`...BB`), which is legal for an unaligned 32-bit load
  on the 3DS.

### Good news from the same runs

- The inline alpha test removes the CPU-shaded program for RF4 too: the GPU
  compiles it, and the game keeps drawing with it. That fix is automatic
  for RF4 on this renderer since `17d01d3`.
- The crash is not the PowerVR compiler any more; it is in recompiled game
  code / fastmem.

### Next experiments

1. **Recompiled off.** In the game's Advanced settings turn `recompiled`
   off (or run a build that refuses the library) and reach the same scene.
   If the freeze is gone, the fault is in the recompiled code or its
   fastmem page; if it stays, it is in the shared memory/guest path. It
   will be slow (4 to 5 fps) but it is the cleanest split.
2. **Symbolise `+0x4e59a0`.** The library is in the app's private storage,
   so pull it out through a launcher action (copy `code/<id>.so` to the
   app's files directory) and run `arm-linux-gnueabihf-nm`/`objdump` on it.
   The recompiler names functions after their guest addresses, which gives
   the exact guest function to compare with `title.hints` and the ROM.
3. **Log the guest address of fastmem fills.** Count and print them in the
   `fps=` line (`fastmem::FAULTS` already counts them, but the address is
   not kept). That says whether the page is filled once and the game then
   hangs on zeros, or the same page faults repeatedly.
4. Only after 1 or 2: decide whether the guest code is reading a page the
   guest unmapped (a use-after-free the console tolerates because the page
   stays mapped) or the emulator lost a mapping it should have.

### Workaround candidates

- If the page is one the guest unmapped but the console keeps readable,
  `fastmem` already gives zeros on the first touch, so the game should not
  fault again; the hang then needs the guest's next state, not the fault.
- If it is a recompiler bug, adding the function to `title.hints` only
  makes the interpreter run it **on the next build** of `title.so`; the
  current library was built without it.