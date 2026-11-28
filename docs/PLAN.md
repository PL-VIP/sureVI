# sureVI plan: GTA VI at Series S level on a 6 GB / 16 GB laptop

Written 2026-11-28. Reference machine: Legion 5 Pro 16ITH6H, i7-11800H (8C/16T), RTX 3060 Laptop 6 GB, 16 GB RAM,
14 GB page file (commit limit 29.8 GB), Windows 11 26200.

## Target

| | Series S (what we match) | sureVI target on the reference laptop |
|---|---|---|
| Frame rate | 30 fps | 30 fps median, 95th percentile frame under 50 ms |
| Internal resolution | ~1280×720 (game's Series S profile) | Series S profile, upscaled by DLSS to 1920×1080 or 2560×1600 |
| Memory | 10 GB unified (8 GB for the game) | engine commit under 14 GB (fits 16 GB RAM with the default page file); VRAM under 5.5 GB |
| Ray tracing | game's own RT effects | off at first, with the base's light estimate in its place |
| Stability | — | 60 minutes without a crash or a device removal |

## What the measurements already tell us

These come from the base's own documentation (`docs/findings.md`, `docs/windows-memory.md`) and from the other
reference projects. None of them is from this laptop yet.

1. **The CPU is the wall, not the GPU.** On an RTX 5070 Ti Laptop (Series X profile) a frame took 383–410 ms,
   most of it on the thread that prepares GPU submissions. Turning on DLSS or lowering the internal resolution
   changed nothing. On desktops the same thread sets the frame at 26–35 fps. The console has one memory shared by
   CPU and GPU and the PC has two, so every frame the engine watches, compares and copies memory between them.
   Kelvaroq measured this loop at about two thirds of a heavy frame.
2. **RAM does not fit.** The base needs 32 GB. On a 32 GB machine with an 8 GB GPU in the Series S profile, it
   reached 32 GB of system commit and was killed on the first scene load. On AMD it reached 40–46 GB private:
   command-list allocators 9 GB, memory windows 7 GB, uploads 4 GB. This laptop's commit limit is 29.8 GB.
3. **6 GB of VRAM is below anything tested.** On 8 GB the 3D view stayed black: 1.5–3 GB was held back for future
   render targets, and the texture queue waited for room.
4. **The GPU itself has headroom at Series S resolution.** An RTX 3060 Laptop has nominally 2–3 times the shader
   throughput of a Series S. The costs that are specific to 32-lane NVIDIA GPUs are known: wave64 programs run as
   two halves, and the water light passes cost about 15 ms, so the base already leaves them out.

## Phases

Each phase ends with a measured result on the reference laptop, recorded in `docs/measurements.md`: build, profile,
scene, medians. A phase that does not move its metric is reverted, not kept.

### Phase 0: baseline (now)

`Baseline.cmd` builds the unmodified base, translates the shaders for 32-lane waves and plays the Series S
profile for 4 minutes while it samples commit and VRAM. The questions it answers:

- Does it build here, and does every shader translate (25,760 expected, 225 known failures on wave32)?
- How far does it get: menu, intro video, first scene, gameplay?
- Peak system commit, engine private bytes, dedicated and shared VRAM.
- Frame rate and the `preparing` time from the engine's 10-second log lines.

Expected outcome: it reaches the menu, then either exhausts commit on the first scene load or loads to a black or
partial 3D view. Either result is useful, because it shows which wall comes first.

### Progress (2026-11-28)

- Done: render-target reserve follows the budget, which brings character heads back. Small textures are placed at
  4 KiB multiples, so the same gameplay scene runs at 10 fps instead of 2.4 (GPU time 50 ms instead of 340 ms).
  Details in `docs/CHANGES.md` and `docs/measurements.md`.
- Open: system commit sits at 33.5–34.5 GB of the 35 GB limit in every run. One run ended with E_OUTOFMEMORY
  when a cutscene was skipped. Where the process's 17–18 GB of private memory goes, as measured: about 6.8 GB
  is write-combined (host copies of title memory for the GPU), about 2.7 GB is 4 MiB regions, about 2.6 GB is
  64 MiB regions, and about 2.4 GB is two fixed regions. The game's own title memory is about 5.4 GB of mapped
  sections.

### The way to 30 fps on the reference laptop (2026-11-28)

Where a frame goes now: 16.4 fps standing (61 ms), 8-13 fps walking, the card 94-97 % busy. In the timing run
(diagnostics build, `docs/measurements.md`) the title's own commands took about 51 of about 92 ms on the card; the
rest was our own work: about 150 hash and 350 compare passes over card copies and about 4,900 fills a frame. Scaled
to the plain build that is roughly 34 ms of title work and 27 ms of ours (an estimate). 30 fps is 33 ms, so both
have to shrink: ours almost to nothing, the title's by a few ms.

1. **Switch experiments, no code (A/B on a fixed scene).** DLSS Ultra Performance and the title's lower
   `fsrQuality` tell how much of the title's time follows pixels (here, unlike on the 5070 Ti, the card is the
   limit). `VICTORY_CARD_STEPS=1/2`, `VICTORY_WIDE_MERGE=1` and `VICTORY_CARD_BUFFERS_MIN_KB=64` have not been
   measured on this laptop.
2. **Our card work from ~27 ms to a few.** One dispatch over a table of ranges instead of hundreds of small hash
   and compare passes with barriers between them; compare only what the CPU reads back; join the ~4,900 fills
   into a few copies from one buffer. Expected: -15 to -20 ms.
3. **The title's shaders on 32-lane waves.** Find which of the heaviest pipelines are wave64 programs run as two
   halves and improve their lowering. Expected: -3 to -8 ms.
4. **Walking as fast as standing.** Every pipeline built ahead of time (`victory preload`), texture refreshes
   (7.7 ms a frame of CPU) spread over frames. Target: walking within 10-15 % of standing.
5. **Below Series S settings**, only if 1-4 fall short, and only by the owner's decision.

Frame generation (FSR 3, 2x) comes after a real ~25 fps, not before: it does not lower input latency.

**Update after the first measurements (same day).** Step 1: Ultra Performance (360p scene) is 2 % faster than
Performance (540p), and shows glitches: the frame does not follow pixels. `nvidia-smi dmon` during play: SM busy
98 % of the time at full clocks, yet 75 of 130 W, memory controller 9 %, and 3.4 GB/s over PCIe to the card
(~290 MB a frame, of which our uploads explain ~60 MB). VRAM sits at the DXGI budget (5.1 of 5.1 GB). By bandwidth,
our hash and compare passes are ~2 ms, not ~27. So step 2 changes: first find what the card reads over PCIe each
frame (title memory read in place, or resources the driver moved out of VRAM at the budget) and keep it in VRAM;
the batching of our passes comes after, and only if a measurement shows it matters.

**Second update (Nsight GPU Trace, same day).** The PCIe lead was wrong: no VRAM was demoted, PCIe ran at 10 % of
its peak, and moving 460-700 MB of windows and more buffer copies to the card changed nothing. What the trace
shows instead: the card is active the whole frame but reaches 16 % of its SM throughput, and its front end waits
for the card to go idle 36 % of the frame (689 times), between ~8,200 dispatches and ~4,500 draws. So the lever is
**serialisation**: find which barriers and transitions make the card drain (ours from the translation, or the
title's own waits translated wider than the console needed) and make them narrower or fewer, and look at how small
the dispatches between them are. `VICTORY_CARD_AWAKE=0` is within noise.

**Third update.** Counting what is recorded between barrier groups: of ~807 a frame almost all follow real shader
work, so dropping empty ones gains nothing (`VICTORY_LEAN_BARRIERS`). The groups themselves are now read for what
they order (`VICTORY_GROUP_ACCESS`, `docs/CHANGES.md`); the next run's frame line gives the split. Also: the A/B
scene so far (the opening cutscene, Lucia at the window, ~12 fps) is light; the first mission's gameplay ran at
2–3 fps for the user. **The next measurements and the next profile belong in mission 1 gameplay**, with a driven
route there.

### Phase 1: fit in memory (stability before speed)

The goal is engine commit under 14 GB and VRAM under 5.5 GB, with the first mission visible and playable at any
frame rate.

- **Measure ownership first.** `VICTORY_MEMORY_MAP=1` and the F3 panel show what each part of the engine holds.
- **Command-list allocators (9 GB on AMD).** Recycle allocators per frame instead of growing them. Cap how far
  ahead lists are recorded.
- **Memory windows and shadow copies (7 GB).** Back only the title pages the GPU actually reads, not whole
  reservations.
- **Uploads (4 GB).** A fixed ring sized for 6 GB GPUs (`VICTORY_TEXTURE_STAGE_MB`, `VICTORY_CARD_BUFFERS_MB`,
  `VICTORY_QUEUE2_LANDING_MB` at their "smaller configurations" values, then lower).
- **Pipeline workers.** Throttle them as commit headroom falls (fxceless proposal #777). Each driver compile can
  take gigabytes.
- **Render-target reserve.** Size it from the Series S targets the game actually creates, not a fixed 1.5–3 GB
  (VIctory-NVIDIA #76).
- **Textures.** Drop the top mip of large textures when the DXGI budget is tight; this is what the console does on
  Series S. Keep a valid lower mip resident until its replacement has uploaded (DexNom's rule against black
  materials).
- **Laptop profile.** One switch set, chosen automatically below 8 GB of VRAM or 24 GB of RAM: Series S, frame
  generation off and never made ready (it costs about 1.4 GB), RT off.

### Phase 2: break the CPU wall

The goal is the submission thread's `preparing` median under 25 ms in the first open-world scene.

Candidates, in the order the reference measurements suggest:

1. **GPU-resident title memory.** Keep the game's GPU-visible memory in video memory behind the card's page
   tables, and move only the pages the CPU really touches. This is Kelvaroq's approach: under 8 MB copied per
   frame instead of over 100 MB, and loading screens at a locked 30 fps. Their code is not public yet, so this is
   our own implementation from the published description. On a 6 GB card it has to share VRAM with textures,
   which ties it to phase 1.
2. **Two frames in flight end to end.** Today each submission is prepared, sent, waited for and copied back
   before the next one is looked at. The base calls this "the one lever left" on the laptop.
3. **Narrower write tracking.** On the laptop, a 32-byte upload fill waited behind shader writes declared over a
   174 MB view. Track written pages, not declared ranges, as DexNom started doing for ray-tracing buffers.
4. **The i7-11800H itself.** It has 8 cores and supports AVX-512. Pin the submitting thread to a free core, use
   AVX-512 in the compare and copy paths where it is measured to help, and keep worker counts under the core count.

### Phase 3: GPU and picture

- DLSS Super Resolution from the Series S scene to the panel (the RTX 3060 runs DLSS SR, but not DLSS frame
  generation).
- Optionally, FSR 3 frame generation at 2x once a real 30 fps is reached. It is not used to mask a lower rate.
- Profile the remaining heavy passes on Ampere: the wave64 halves, the left-out heat-haze pass and decal defrag.

### Phase 4: no stutter

- Translate every shader and build every recorded pipeline ahead of time (`victory preload`), and ship the
  pipeline book with sureVI's own settings.
- Keep the driver cache tied to a fixed program path, because NVIDIA keys it per path.

### Phase 5: package

- A `sureVI.exe` launcher with the laptop profile, a first-run check (GPU, driver, page file, Optimus preference)
  and a clear message when the machine is below the minimum.
- Publish the measured minimum requirements.

## Risks

- The CPU wall might not come down far enough on an 8-core laptop CPU even with the memory layer. The fallback is
  to accept 30 fps in interiors and 20–25 fps in the open world, with frame generation on top.
- 6 GB of VRAM might not hold the game's Series S working set plus PC-side copies. The fallback is lower texture
  mips than Series S.
- Upstream moves fast, with several forks changing the same files daily. We keep the crate layout so that fixes
  can be merged, and we keep our own changes small and in separate commits.
