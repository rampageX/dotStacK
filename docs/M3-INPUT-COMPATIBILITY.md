# M3 — mixed input compatibility, SDR output only

Status: planned, conditional on v1.0.0 remaining stable. Base: v1.0.0 (`543a605d1cbc0209acd3056df5fe7772c6ee91da`). When development starts, use a separate `test/m3-mixed-input` branch, not main. No formal release before real hardware acceptance.

## Scope

- Accept mixed SDR BT.709 / BT.601, HDR10 (PQ/BT.2020), HLG (BT.2020), progressive and interlaced video in any of the existing four slots, with still/GIF compatibility retained.
- Output remains progressive SDR BT.709 limited, H.264 8-bit or HEVC/AV1 10-bit, with the existing CFR/timing, audio, geometry and export verification behavior. No HDR/HLG output or HDR metadata passthrough; Dolby Vision dynamic processing and HDR10+ dynamic mapping are outside this milestone.
- Detect and retain each source's transfer, primaries, matrix, range and field order separately. Log inferred or conflicting metadata and unknown field order; preserve existing SDR inference rules and never guess PQ/HLG solely from resolution or bit depth. Unsupported inputs fail explicitly.

## Proposed GPU architecture (to verify)

1. NVDEC video decode on the selected NVIDIA GPU.
2. For genuinely interlaced content, apply GPU deinterlacing before crop/scale/rotation; investigate the compatible FFmpeg build's CUDA deinterlacing filters and field order handling. Preserve progressive sources unchanged. Define field-rate vs frame-rate policy explicitly, including mixed-field flags and final CFR mapping.
3. Per-source normalization: HDR10/PQ and HLG tone-map and gamut-map separately into the common BT.709 SDR working/output space on GPU, using the existing Vulkan/libplacebo route and proven FGS HDR-to-SDR behavior as reference. Determine tone-map target/algorithm and metadata handling in the feasibility test, not by assuming defaults. Avoid double tone mapping or applying HDR conversion to SDR sources.
4. GPU crop/scale/composition, CUDA NVENC and independent NVDEC output verification. Retain the existing accepted progressive SDR fast path, explicit still/GIF host exceptions and bounded display-only readback for previews. Production video processing must not silently fall back to CPU.

The preview opening thumbnails, full-source crop view and exact timeline preview must resolve the same per-source conversion and deinterlacing rules as export. Preview does not alter output timing.

## Batched hardware acceptance

- Keep all M1/M2 regression cases and compare unchanged SDR-only output geometry/timing and color samples against the baseline.
- Individual PQ and HLG fixtures (gray ramp, highlights, saturation plus representative real footage); mixed PQ/HLG/SDR canvas; BT.601 alongside BT.709 and HDR; verify actual tone mapping and gamut conversion against independent reference samples, not metadata alone.
- Interlaced TFF/BFF and progressive controls; MPEG-2/H.264 where the hardware supports them; moving field landmarks and alternating lines to catch combing, wrong field order, timing/frame loss, incorrect SAR/crop/rotation and audio sync. Include a mixed interlaced/HDR/HLG/SDR four-slot composition.
- Verify each encoder that is actually available on T600 and RTX 4080; AV1 on T600 is N/A only for explicit unsupported hardware. Verify exact timeline frame count, duration, progressive scan, BT.709 limited tags, output depth, clip range and GPU evidence. Compare preview vs independently decoded output at matching frame positions using bounded reference samples.
- Include missing/contradictory HDR tags, unsupported codec/field handling, cancellation, source replacement, project reload and no-fallback negative tests. Keep reports and test package automatically zipped; record patched FFmpeg version/build hash and GPU/driver. CI cannot substitute for real hardware acceptance.

No implementation or performance claims are made by this plan.
