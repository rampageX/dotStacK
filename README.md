<p align="center">
  <img src="assets/dotstack-logo.png" alt="dotStacK" width="96">
</p>

# dotStacK

**GPU-first video composition for Windows.** Arrange up to four videos, still images or GIFs on a single canvas, crop and resize each source, and export the composition as an MP4.

[Download the latest release](https://github.com/rampageX/dotStacK/releases/latest) · [Changelog](CHANGELOG.md) · [Technical documentation](docs/TECHNICAL.md)

## Features

- Twelve layout presets, from two-way splits to asymmetric and four-tile arrangements.
- Free rectangular layouts: drag shared boundaries to resize adjacent tiles, or enter exact positions and dimensions.
- Independent source crop, cover/contain fitting, trim and time offset.
- Adjustable gaps, outer margins and canvas color.
- Drag-and-drop replacement directly onto a tile, opening previews and automatic frame preview when the timeline slider settles.
- Select one audio track from any loaded video, or mute the result.
- H.264 8-bit, HEVC 10-bit and AV1 10-bit NVENC export (hardware permitting), with selectable output frame rate, duration and QP.
- Project save/open, undo/redo, portable settings, and a resizable Source/Output inspector.

## Requirements

- Windows x64 and an NVIDIA GPU with working CUDA, Vulkan, NVDEC and NVENC, with a current compatible driver.
- **[Download FGS FFmpeg Master — Windows x64 Static](https://github.com/rampageX/FFmpeg/releases/download/fgs-2026.12.20-tritium/FGS-FFmpeg-Master-Windows-x64-Static.zip)** and use its matching ffprobe ([release details](https://github.com/rampageX/FFmpeg/releases/tag/fgs-2026.12.20-tritium)). Use the patched Master, not the unpatched Stable 9.1 build; ordinary FFmpeg builds are not guaranteed to work.
- A writable program directory. No installation or administrator access is required. FFmpeg is not bundled.

## Quick start

1. Extract the Windows x64 ZIP to a writable folder and open `dotstack.exe`.
2. Click **FFmpeg** and choose your compatible `ffmpeg.exe` (or place both FFmpeg and ffprobe next to dotStacK). The app checks the available encoders on first use.
3. Choose a canvas preset and click **Apply preset**. Drag a file onto the desired tile; dropping outside a tile replaces the selected tile.
4. Drag the highlighted separators to adjust layout; select a tile and use **Source** to crop, fit or trim it. Set the gap, margin and space color above the canvas.
5. Scrub the **Output frame** slider to preview a synchronized output frame. Set encoding, audio and timing in **Output**.
6. Use **Test export 5s** for a short verification export or **Export MP4** for the full composition. Choose a new destination file.

The first encoder check may take a moment. Subsequent launches reuse a valid local cache; use **Recheck NVENC** to force a new test. Settings, hardware cache and window placement live beside the executable. Diagnostic logs from actual work are grouped under the portable logs folder; ordinary launch/exit does not create a report ZIP. Saved projects are separate JSON files and reference the original media without modifying it.

## Current scope

Version 1.0 supports SDR BT.709 output, including conversion from supported BT.601 sources. HDR, continuous playback, audio mixing and software video fallback are not supported. Preview is frame-based, not a live player. Encoder/decoder availability depends on the GPU; unsupported hardware paths fail explicitly rather than switching to CPU processing.

## License

MIT. Third-party notices are included with the Windows package.
