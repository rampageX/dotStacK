First stable release of dotStacK, a GPU-first video composition tool for Windows.

- Compose up to four videos, still images or GIFs with flexible layouts, crop, trim and customizable spacing.
- GPU frame previews, H.264/HEVC/AV1 NVENC export (hardware permitting), and independent NVDEC verification.
- Portable settings and hardware capability cache beside the executable.

## Required FFmpeg build

**[Download FGS FFmpeg Master — Windows x64 Static](https://github.com/rampageX/FFmpeg/releases/download/fgs-2026.12.20-tritium/FGS-FFmpeg-Master-Windows-x64-Static.zip)** · [FFmpeg release details](https://github.com/rampageX/FFmpeg/releases/tag/fgs-2026.12.20-tritium)

Use the patched **Master** build, not the unpatched Stable 9.1 build. dotStacK requires the CUDA/Vulkan interop patches. FFmpeg is not bundled.

Extract the dotStacK Windows x64 ZIP to a writable directory. In dotStacK, click **FFmpeg** and select the extracted patched ffmpeg.exe; keep the matching ffprobe.exe beside it.

[User guide](https://github.com/rampageX/dotStacK/blob/v1.0.0/README.md) · [Changelog](https://github.com/rampageX/dotStacK/blob/v1.0.0/CHANGELOG.md) · [Technical documentation](https://github.com/rampageX/dotStacK/blob/v1.0.0/docs/TECHNICAL.md)
