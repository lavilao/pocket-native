# Pokémon Ultra Sun on Redmi 9A

## 2026-12-02

- Reproduced the black screen on Pocket Native 0.6.5 (armeabi-v7a). The SD-card install completed emulated frames without producing either screen image.
- With an internal-storage test copy, Android tombstones showed a SIGSEGV in the PowerVR GE8320 compiler (`libusc.so+0x16e24c`) during drawing. The recompiled ARM guest kept running before that crash.
- The existing shader crash list let the internal copy reach language selection after multiple launches. The `stand-in` setting still led to software draws and about 2–3 FPS at that menu. The real-time GPU setting did not improve it.
- An earlier crashed test left an empty save archive in the internal copy. A fresh test archive produced `/main` and opened it successfully on relaunch. The SD-card install had no save archive at the time of inspection.
