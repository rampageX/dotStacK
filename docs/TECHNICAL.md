# dotStacK technical documentation

## Architecture and GPU contract

Rust owns project planning, metadata, asynchronous jobs, capability detection and validation; the native CUI interface uses a C bridge. The accepted FFmpeg graph decodes video to CUDA hardware frames, derives Vulkan from the selected NVIDIA device, uses libplacebo for crop, scaling, color conversion and rectangle composition, and derives CUDA again for NVENC. There is no automatic CPU video fallback. Still/GIF decoding and small generated background inputs are explicit CPU exceptions.

The compatible FFmpeg build must support CUDA/NVDEC/NVENC, Vulkan, libplacebo multi-input geometry options, CUDA/Vulkan interop and the NVIDIA Vulkan initialization flags `disable_multiplane=1` and `disable_host_image_copy=1`. Use the matching ffprobe. NVIDIA device selection is by name rather than a hardcoded Vulkan index.

Preview evaluates the same project geometry and temporal rules, scales the composed frame on GPU to a bounded display size (long edge at most 960 pixels), then performs an explicit hardware download and display conversion. The preview window caches up to five exact frames. Opening thumbnail black detection uses bounded RGBA samples. This is not a zero-copy display path, continuous playback, or optimized random seek.

Output is SDR BT.709 limited, H.264 8-bit or HEVC/AV1 10-bit. Even-pixel geometry is required. Metadata validation and full NVDEC frame-count verification occur before committing output; staged results and diagnostic logs are retained on failure. One selected audio stream is encoded as AAC, with no mixing. Missing SDR tags are inferred only for unspecified fields and require operator confirmation at export.

## Portable files

All application-managed settings and caches reside alongside `dotstack.exe`:

| File | Purpose |
| --- | --- |
| `ffmpeg-path.txt` | Selected FFmpeg executable |
| `nvenc-capabilities.json` | Definitive codec probe results keyed by cache schema, GPU UUID/driver and FFmpeg identity |
| `dotstack-settings.json` | Applied default canvas, layout, spacing, color and encoding/timing settings |
| `dotstack-window.json` | Window placement and inspector divider |
| `logs/session-*` | Diagnostic plans and logs (created only when needed) |
| `m2-results-*.zip` | Explicit `--diagnostics` test mode only |

Version 1.0 does not read, migrate or write the old testing-only LOCALAPPDATA cache. Its first launch checks hardware once unless a matching portable cache already exists. No registry configuration is required. Users can optionally copy the old nvenc-capabilities.json beside the EXE manually; it is reused only on an exact FFmpeg/GPU/driver match. The application never reads or deletes the old AppData file. A successful definitive probe writes the local file and surfaces its cache status; an incomplete or unidentified probe reports why it was not cached. Projects reference source paths; sources are not modified.

## Build and verification

Windows x64, Rust stable MSVC, CMake 3.21+, Visual Studio C toolchain, Python 3 (build only). CUI is pinned in `ui/CMakeLists.txt`.

```powershell
cargo test --locked
cargo build --release --locked --bins
cmake -S ui -B ui-build -A x64
cmake --build ui-build --config Release
ctest --test-dir ui-build -C Release --output-on-failure
$env:CUI_LIB_DIR = (Resolve-Path ui-build/lib).Path
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo build --release --locked --features ui --bin dotstack
python ui/make_icon.py ui-build/lib --verify-exe target/release/dotstack.exe
```

Windows CI runs Rust and native CUI tests, then builds the GUI and verifies the embedded icon. CI does not replace real NVIDIA hardware testing. The independent GPU preview selftest is available via `dotstack.exe --preview-selftest` (configure FFmpeg first); its report ZIP excludes generated media.

## Acceptance records

- [M0 feasibility](M0.md), [M0.2](M02.md), [M0.3](M03.md), [RTX 4080](M0-RTX4080.md)
- [M1.1](M11.md), [M1.2](M12.md), [M1.3 normalization and GPU acceptance](M13.md)
- [M2 UI development and acceptance](M2.md), [M2 handoff (historical)](HANDOFF-M2.md)

M2 Test 18 (`03a0f3d8868ed6d5f894668eeb56d2087c7c98e3`) was accepted by the operator on 2026-12-21. Earlier independent GPU selftests: T600 Test 12, 12 PASS / 1 N/A / 0 FAIL (AV1 NVDEC unsupported); RTX 4080 Test 15, 15 PASS / 0 FAIL including AV1 10-bit NVENC and NVDEC verification. The 1.0 release retains the tested GPU paths and updates only release packaging, branding, default FFmpeg discovery and cache location.

## Release dependency policy

Every public release must include a prominent direct download link to the compatible pinned patched FFmpeg Master Windows x64 ZIP and its release details, explicitly distinguishing it from unpatched Stable. Record the exact dependency build used for hardware acceptance; do not imply byte-identical hardware acceptance for a different build. The v1.0.x download recommendation is [FGS FFmpeg Master Windows x64](https://github.com/rampageX/FFmpeg/releases/download/fgs-2026.12.20-tritium/FGS-FFmpeg-Master-Windows-x64-Static.zip) ([release](https://github.com/rampageX/FFmpeg/releases/tag/fgs-2026.12.20-tritium)). Keep the application's ZIP separate from FFmpeg.

## Next milestone

[M3 — mixed input compatibility, SDR output only](M3-INPUT-COMPATIBILITY.md). Planned after v1.0.0 operational stability; not yet implemented.
