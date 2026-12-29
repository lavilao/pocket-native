# Fork maintenance

Before merging upstream, resolving merge conflicts, or changing Android build,
fastmem, renderer or shader code, read:

- [`docs/FORK.md`](docs/FORK.md): upstream/merge policy, fork acceptance
  checklist and regression commands. Preserve behavior when upstream moves code.
- [`WORKLOG-vulkan-powervr.md`](WORKLOG-vulkan-powervr.md): device findings,
  known limitations and the distinction between verified results and hypotheses.

Keep ARMv7/on-device compilation, ARM64 behavior, fastmem, per-game driver
controls and automatic PowerVR inline alpha. Preserve MH4U's transparent GAS
fallback (`722b025`) unless a visually tested replacement supersedes it.
Do not clear user saves, shader manifests or driver caches for validation.
