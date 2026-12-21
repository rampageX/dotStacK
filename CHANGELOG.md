# Changelog

## 1.0.1 — 2026-12-21

- Report NVENC cache hits, successful portable writes and reasons for missing cache.
- Avoid creating session folders on idle launches or normal cache hits. Actual work logs are grouped under the portable `logs` directory.
- Disable automatic session ZIPs in ordinary use; explicit diagnostics and GPU selftests retain their report ZIPs.
- Keep the patched FFmpeg Master direct download link in release notes and documentation.
- No changes to GPU composition, preview or export graphs.

## 1.0.0 — 2026-12-21

First stable release, based on the accepted M2 Test 18.

- GPU-first SDR composition and hardware export of up to four video, still or GIF sources.
- Twelve presets, free even-pixel rectangles, adjustable gap/margin/color and bidirectional draggable separators with native cursor feedback.
- Per-source crop, fit, trim and synchronization; output timing, QP and single audio-track selection.
- Automatic opening previews, bounded exact-frame GPU previews, adjacent-frame cache and timeline scrubbing.
- Responsive resizable inspector, project save/load, undo/redo, scoped resets and portable window/settings persistence.
- Real NVENC capability checks, portable hardware cache, export progress and independent NVDEC output verification.
- Production window title, clean Windows x64 ZIP and user-facing documentation separated from engineering records.

Historical milestone and hardware-test records are retained under [docs](docs/TECHNICAL.md).
