Maintenance release of dotStacK.

- Portable NVENC capability cache now reports whether it was saved, reused or why it could not be saved.
- Ordinary launches and cache hits no longer create session folders or ZIPs. Actual work logs are organized under the portable `logs` folder.
- Automatic ZIP reports are retained only in explicit diagnostics or GPU selftests.
- GPU composition, preview and export paths are unchanged.

## Required FFmpeg build

**[Download FGS FFmpeg Master — Windows x64 Static](https://github.com/rampageX/FFmpeg/releases/download/fgs-2026.12.20-tritium/FGS-FFmpeg-Master-Windows-x64-Static.zip)** · [FFmpeg release details](https://github.com/rampageX/FFmpeg/releases/tag/fgs-2026.12.20-tritium)

Use the patched **Master** build, not unpatched Stable 9.1. FFmpeg is not bundled. Extract dotStacK to a writable directory, then select the patched ffmpeg.exe with its matching ffprobe.exe beside it.

Existing portable settings and valid NVENC caches can be retained when updating.

[User guide](https://github.com/rampageX/dotStacK/blob/v1.0.1/README.md) · [Changelog](https://github.com/rampageX/dotStacK/blob/v1.0.1/CHANGELOG.md) · [Technical documentation](https://github.com/rampageX/dotStacK/blob/v1.0.1/docs/TECHNICAL.md)
