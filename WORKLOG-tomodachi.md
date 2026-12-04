# Tomodachi Life on Redmi 9A

Tomodachi Life, title `000400000008C300`, on Pocket Native 0.6.5 (armeabi-v7a),
Redmi 9A, Android 11, PowerVR Rogue GE8320, driver `1.13@5776728`.

## 2026-12-03

### The same shader crash as Ultra Sun

- First launch reached the game, then the process died in the `gles` thread:
  `fatal signal Segmentation fault ... at libusc.so+0x16e24c`, fault address
  `0xff00025c`, called from `libGLESv2_mtk.so`. This is the same
  `PVRUniFlexCompileToHw` crash the GE8320 hits in Pokémon Ultra Sun and
  Monster Hunter 4 Ultimate.
- The game folder's switches were set to **Inline alpha test**
  (`ZAKURO_FS_DEBUG=discard-inline`), written to `data/launcher-env.txt` by
  the game list. With it the game runs: the save loads and gameplay
  continues, at 30 fps.
- The crash and the fix are the same as in `WORKLOG-pokemon.md`: UniFlex
  dies on the alpha test's `discard` block that calls `compare()`; written
  inline (`if (!(color.a < reference.x)) discard;`) it compiles. The switch
  is per game; the automatic form is still gated to Ultra Sun.

### Missing Mii faces

- Tomodachi Life imports Miis and starts, but no face is drawn on them.
- The Mii data archive (`CFL_Res.dat`) is the models and textures Miis are
  drawn from. Pocket Native only found `sysdata/CFL_Res.placeholder.dat`,
  the open-source head with no face, and logged
  `Mii heads (experimental): using the open-source placeholder, heads with no faces`.
- Azahar documents the same: its `user/` folder must carry the Mii Maker
  system title. `user.rar` (the one Azahar already uses, at
  `~/.local/share/azahar-emu/user.rar`, also in Downloads) holds:
  - `nand/.../title/0004009b/00010202/content/00000000.app.romfs`, the Mii
    Maker resources. Its RomFS level-3 table names one file, `CFL_Res.dat`:
    1,083,400 bytes from `file_data_offset` (0x90) + 0.
  - `nand/.../extdata/00048000/F000000B/user/CFL_DB.dat` (310,560 bytes),
    the Mii Maker database of the Miis made on that console.
- `CFL_Res.dat` was extracted from the RomFS table (magic `0x28`, file
  metadata at 0x58, UTF-16 name `CFL_Res.dat`).
- Where it goes is constrained on Android 11:
  - the app has no all-files access, so it cannot read `Download/`;
  - adb cannot create new files in another app's `Android/data` on the SD
    card, so `adb push` into the game folder fails with `No such file or
    directory`.
  - The app can read its own files directory and write its own game folder.
- So `CFL_Res.dat` was put in the app's files directory,
  `/storage/emulated/0/Android/data/io.github.pocketnative.test/files/CFL_Res.dat`,
  and `android/src/lib.rs::set_up` now copies it to the game's
  `sysdata/CFL_Res.dat` on the first start, looking in:
  1. the game volume's app files directory,
  2. the internal volume's app files directory,
  3. `Download/CFL_Res.dat` on the game's volume and on internal storage.

  The log says `Mii resources copied from ...` and then
  `Mii heads (experimental): using the dumped Mii resources`.
- Pending: confirm the faces show in game, and whether `CFL_DB.dat` from the
  same archive is needed for the "Import from Mii Maker" list. Pocket Native
  still builds its own one-Mii database (`mii_selector::database`).

### State

- The game list's **Switches** entry for Tomodachi keeps
  `ZAKURO_FS_DEBUG=discard-inline` in `data/launcher-env.txt`.
- `CFL_Res.dat` is staged in the app's files directory; the copy runs on the
  next start.
- Branch: `ultra-sun-powervr-bias` (CI 32-bit artifact).

## 2026-12-04

### The crash is the discard, so Tomodachi gets the inline form itself

- `adb logcat -b crash` on the Redmi 9A holds the same tombstone Tomodachi
  produced on its first launch: `signal 11 (SIGSEGV), code 1 (SEGV_MAPERR)`
  in thread `gles`, `#00 pc 0016e24c /vendor/lib/libusc.so`, then
  `PVRUniFlexCompileToHw+105608` from `libGLESv2_mtk.so`. The driver's own
  shader compiler takes the process down, so no run can recover from it.
- That is the alpha test's `discard` block (`compare()` drawn as a switch) in
  the big fragment program, the construct `WORKLOG-pokemon.md` isolated: the
  inline form of the same test compiles. Tomodachi only ran because the game
  list's switch wrote `ZAKURO_FS_DEBUG=discard-inline` for it.
- The automatic form was gated to Ultra Sun and Rune Factory 4, so a
  Tomodachi folder without that switch still crashed. Its runs with the
  switch carried the save and held 30 fps, which is what the gate asks
  before a title joins: `game_with_the_discard_fault` now names
  `000400000008C300` too, and the inline alpha test is applied on the GE8320
  driver `1.13@5776728` without any switch set.
- Monster Hunter 4 Ultimate (`0004000000126300`) hits the same crash and stays
  out until its runs are checked with the inline form.
