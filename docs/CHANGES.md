# sureVI changes to the base engine

The base is the VIctory-NVIDIA tree as of 2026-11-28. Every change sureVI makes to the engine's code is listed
here, newest first, with the reason and how it was measured. Comments in the code mark them with `sureVI:`.

## 2026-11-30: ray-tracing-only work can be left out (off); Hydra's Max-FPS cuts measured

`crates/victory-gpu/src/pipeline/make.rs` (`bvh_only_skin`, `bvh_only_trace`; `VICTORY_SKIP_RT_SKIN=1`,
`VICTORY_SKIP_RT_TRACE=1`), after ToLIManl/VIctory-Hydra c3068b6 ("Stage 14 Max-FPS preset", 15.5 -> 21.5 fps on an
RTX 3060 12 GB with a Ryzen 5 5600X, gameplay). Without the structure builder the title's compute skinning for the
structures and its ray tracing for screen probes and the irradiance cache find nothing.

Measured on the driven route (cutscenes, then the boat standing): with these two and Hydra's two further left-out
shaders 13.83 fps; with all of its Max-FPS cuts (also LOD 0.25, small-object cull 3.5, shadows 1,024, vehicle LOD bias
1.5) 13.83; against 13.72 without. The route cannot show such cuts: in cutscenes the title sets its own detail, and the
timeline showed the card waiting for the title's threads there. Left off until measured in free play.

## 2026-11-30: windows of title memory on a finer grid (RAM)

`apps/victory/src/play.rs` (`VICTORY_WINDOW_KB=256`, `VICTORY_WINDOW_TAILS=1`).

The user's 40-minute session slowed from 10 to 7 fps (preparing 50 to 170 ms a frame) and ended in the title's own
fatal error after a 33-second stall ("Unsignaled CrossQueueBarrier"), with the emergency commit reserve used up. The
machine has 16 GB: in the driven runs the PC had 0.3-1.4 GB free, the process 19-20 GB private of which 2-7 GB in
memory, and 4.9-5.3 GB of the PC's memory shared with the card. A diagnostics census: host copies of title memory
3.6 GB, of them 685 windows outside buffers 2.8 GB, of which only 1.6 GB lies between the lowest and highest address
ever asked for in each (4 MiB windows). `crate::shadow` has a finer grid and windows begun at the first byte asked for,
left off "until a run with the memory line's window counts has shown what the finer grids give". Measured: the PC's
memory shared with the card 4.12 against 5.09 GB, private 18.65 against 19.55 GB, free RAM 1.52 against 0.94 GB, fps
13.43 against 13.72, the worst second 3.6 against 1.6. On by default now. (Sh4rron/XyVI note 32 GB of RAM as the need.)

## 2026-11-30: views fitted to their texture's levels; stand-ins on (128 texels)

`crates/victory-gpu/src/descriptor/host.rs` (`fit_levels`, `LEVELS_FITTED`), `resource.rs` (`fallback_side` 128 by
default), `host.rs` (memory line).

With Windows' Graphics Tools installed for it (and removed after), a diagnostics run with `VICTORY_D3D12_DEBUG=1`
named the call behind the device losses of the stand-ins below: `CreateShaderResourceView` with MostDetailedMip 1 and
MipLevels 7 on a texture of 5 levels, then `RemoveDevice` with DXGI_ERROR_INVALID_CALL. A view described for one host
copy of a texture (every level) was made on another with fewer (a stand-in). Every view of a host texture is now
fitted to the levels the texture has before it is made: its first level within them, its count to their end at most.
Four runs with stand-ins after it (two of them under the debug layer, where both runs before had lost the device): no
device lost, no invalid view reported, 2-3 views fitted a run, 259-655 stand-ins a run of which all but a few were made
whole again; fps 13.40-13.47. So the stand-ins are on by default.

## 2026-11-30: small stand-ins for textures on a full card (off: device losses)

`crates/victory-gpu/src/resource.rs` (`fallback_side`, `low_copies`, `stand_in_fits`, `regrow_low`; `want_level`
keeps a stand-in while the card has no room), `draw.rs` (the texture pass's no-room branch), `host.rs` (the sweep
calls `regrow_low`; the memory line counts stand-ins).

The user asked for missing textures to show in a tiny resolution rather than black, and for whole objects not to go
(an empty slot reads alpha zero too, so alpha-tested leaves and fences vanish). With
`VICTORY_TEXTURE_FALLBACK_SIDE=<texels>` a texture picked by index that finds no room gets a host copy of its levels
within that side (its smallest, at the start of its memory: a few kilobytes), marked as a stand-in; once a second,
with room, up to 384 stand-ins have their slots made due again and the view of a due slot replaces the copy as a
view asking for a larger level does. Measured: 65-240 stand-ins a run, almost all made whole again within the run;
slot-seconds due 98,000-154,000. But 3 of 8 driven runs with it lost the host device ("invalid call", while the
texture pass made textures ready on a full card), against 2 of 75 runs before; limiting it to textures that can have
a stand-in at all and taking the copy's replacement through `want_level` did not stop it (1 of 4). So it stays off
until a D3D12 debug layer run names the call.

## 2026-11-30: large textures kept from their first level of 1,024 texels (on)

`crates/victory-gpu/src/resource.rs` (`max_side`, `cap_level`, `top_cap`; `base_level`, `placed_bytes_from` and the
host copy's base take the cap; `CAPPED` counts), `host.rs` (memory line), `apps/victory/src/play.rs`
(`VICTORY_TEXTURE_MAX_SIDE=1024`).

The title renders at 960x540 with the Series S settings, and on a 6 GB card the texture queue stood at its line in
most of an open-world session: new textures waited, objects black. A level of more than 1,024 texels a side is
sampled only where a surface fills more than the whole render, and is three quarters of its texture. The host copy
of a placed texture already begins at the first level its views show (`VICTORY_HELD_LEVELS`): views of larger levels
show from there (`from_base`), and those levels are neither read nor uploaded nor given card memory. Now that first
level is never below the one whose longer side is within `VICTORY_TEXTURE_MAX_SIDE` (unset or 0: as before). A view
asking for level 0 of such a texture no longer grows its copy (`want_level` weighs the same cap).

Driven route: 3,458 host copies capped, 9.3 GB of title levels not read or uploaded over the run; "no room" in 11 of
80 lines against 21 and 23, fps 14.19 against 13.75 / 13.78, the worst second 5.2 against 2.9. The close-ups of Lucia
(skin, brows) and the boat's lettering are as sharp in the shots. Also found on the way: a timing run of 2026-11-28
gives the texture uploads 8-11 ms of the card a frame, which this cuts at the source.

## 2026-11-30: the water's local-light volumetrics left out (as VIctory-Midrange)

`apps/victory/src/play.rs` (`VICTORY_LEAVE_OUT` adds 6f225b641c5b0708, `CS_TransmissionVolumetrics_Tiled_LocalLights`).

The dark rectangles on the water ahead of the boat sit around the boat's light: the tiles this program shades. As
sh4rron/VIctory-Midrange 5722e72 measured, it takes 6.3 ms of a 72 ms outdoor frame and leaving it out shows no loss
elsewhere. The boat shots of the driven route show the water even around the boat; fps 13.75 / 13.78 in two runs with
it out against 13.49 / 13.70 without. Also tried, from Xyqc/XyVI 7db5188: `EnqueueMakeResident` in place of a
synchronous `MakeResident` (13.75 against 13.78 fps, the waits for residency 44.7 s against 36.2 s a run): not taken.

## 2026-11-30: textures made in free pieces of the blocks on a full card (from XyVI / cool_fox #166; on)

`crates/victory-gpu/src/pool.rs` (`only_free_pieces`, `fits_free`; blocks in use cut before empty ones),
`draw.rs` (`fill_free_pieces`, `HEAP_TEXTURES_IN_FREE_PIECES`), `resource.rs` (no texture of its own on that path),
`host.rs` (the memory line counts them). Ported from Xyqc/XyVI a253942 (an RTX 3060 Laptop line), itself cool_fox
#166.

The user, after the fixes of the morning: still many missing textures in the open world. Their session: "no room" in
59 of 106 lines, with 0.5-0.6 GB of the texture blocks free in pieces all the while. Blocks go back to the card only
when no texture is left in them, so while the title streams textures in and out the free pieces add up, and a new
texture that would fit in one waited for room all the same. Now on a card over its line a texture that fits in a
free piece of a block there is is made there (it takes none of the card's memory that is not ours already); a piece
gone by then holds the slot back as before. `VICTORY_FILL_FREE_PIECES=0`: as before. Driven route: slot-seconds due
185,360 against 449,385, the largest queue 3,665 against 11,721, about 225,000 textures made in free pieces (6
found their piece gone), fps 13.49 against 13.70 (within the spread), shots right.

Also measured and left off: `VICTORY_LEVELS_ON_DEMAND=1` ("no room" 67/79, 7.35 fps: harmful here too, as
sh4rron/VIctory-Midrange found) and `VICTORY_CARD_BUFFERS_MB=256` ("no room" 2/77, but buffers read from the PC's
memory: 5.06 fps).

## 2026-11-30: VIctory-Hydra's faster BCPack decoder

`crates/victory-formats/src/bcpack.rs`, replaced by ToLIManl/VIctory-Hydra's of a68a9b6 ("faster bit-exact BCPack
decode", GPL-3.0-or-later): the same public interface, rANS lookups of a model kept together and branchless symbols.
The title streams most textures through DirectStorage as BCPack, decoded on our workers. The crate's tests pass as
before (11), and the throughput benchmark (`bcpack_throughput`, release) gives 77.1 / 78.0 / 55.3 MB/s out for BC1 /
BC4 / BC7 against 70.6 / 67.3 / 40.5 before: 9, 16 and 37 % more.

## 2026-11-30: frame generation leaves the black bars of cutscenes alone (on)

`crates/victory-gpu/src/streamline/bars.rs` (new), `streamline/fsr.rs` (`generation_rect`).

The user: with FSR 3 frame generation the black bars above and below cutscenes flickered. FidelityFX was always told
to generate the whole back buffer, and in the bars the scene's depth and motion vectors hold nothing, so generated
frames smeared the picture into them. FidelityFX takes an area to generate (`generationRect`, "in case only a part
of the screen is used e.g. due to movie bars"). A compute pass over the colour it is given now marks each row with
anything brighter than black, a read-back a few presents later finds the bars (black at both ends, as many rows at
each within a hundredth of the height, 4-25 % of it each, the same twice), and the area left is given.
`VICTORY_FG_BARS=0`: the whole picture, as before. Bursts of 12 window pictures 120 ms apart at five cutscene moments:
14 of 60 pictures with lit rows in the bars without it (the picture smeared into the bottom bar), 0 of 60 with it.

## 2026-11-30: the card's clock keeper off; where a mission-1 frame goes

`apps/victory/src/play.rs` (`VICTORY_CARD_AWAKE=0`), `crates/victory-gpu/src/host.rs` (`VICTORY_LAND_ASIDE`, off;
named timeline spans inside the sweep).

Measured on the driven mission-1 route with frame generation on:

- `nvidia-smi dmon`: with the clock keeper the card reads 98 % busy, but the keeper itself keeps it so. Without it,
  89 % (single seconds down to 41-71 %), at full clocks (1,950 MHz) and 83 of 130 W: the card is busy but not
  loaded, as the Nsight trace said (16 % of its SM throughput, waits for idle 36 % of a frame).
- The keeper costs the title: 14.21 and 14.46 fps without it against 12.94, 13.18, 13.44 and 13.71 with it. Off by
  default now.
- A timeline of the diagnostics build (`VICTORY_TIMELINE`, the boat at 250 s, the plane at 330 s): the card ran
  33-65 ms of 62-99 ms frames. In the boat scene the chain to the next submission ran through the title's own threads
  (33-36 ms of the title's CPU work outside our spans) and through read-backs that tell the title what the card did
  (up to 34 ms); 8.5-8.9 ms of the card's idle time a frame stood behind the submitting thread resetting landed lists
  (some 340 resets a frame, single ones up to 17 ms). `VICTORY_LAND_ASIDE=1` leaves that to the helper thread: the
  resets leave the chain, but the idle time is taken by the next cause, 13.71 against 13.44 fps: within the spread,
  so it stays off. The sweep (once a second, the card idle) took 4.7-14 ms; its parts are named on the timeline now.

So 20 rendered frames a second needs the card's own time cut, not ours on the CPU: the barriers between the title's
~8,000 small dispatches (`docs/PLAN.md`, the next wall).

What a barrier hazard check could reach (`draw.rs` `ORDER_NEXT`, a line every five seconds): of 884 barrier groups a
frame that order writes, about 350 come right before a dispatch, and about 310 of those stand between two dispatches
whose programs reach memory only through their bindings (not title memory by address, not views picked from the
heap). The rest come before another group or the end of a list, where they hold nothing up. So at most ~310 drains a
frame are candidates, and only those where the second dispatch does not read what the first wrote: the title places
these groups on purpose, so most will be real dependencies.

Measured with `VICTORY_BARRIER_PROBE=1` (`draw.rs` `touches`: each dispatch's ranges of title memory from its
bindings, buffer views by their range, textures by their memory, root views to the end of their copy; counted only,
every barrier still recorded): per frame ~379 such groups before a dispatch, ~129 with both sides' ranges known, of
those ~95 where a write meets the other side and ~34 where nothing meets; ~156 views a frame had no range (placed
textures above all). So a hazard check would leave out ~34 of the ~690 waits for idle a frame for certain, ~100 if the
unknown ones went alike: 1-5 % of the card's time, not worth the risk of a wrong order (the narrow barriers of
`VICTORY_GROUP_SYNC` distorted faces). Not taken further.

## 2026-11-30: static-sampler pipelines kept in the library; the rest of the engine's quality patches (on)

`apps/victory/src/play.rs` (`SETTINGS`): `VICTORY_LIBRARY_STATIC_SAMPLERS=1`, `VICTORY_TREE_TESS=0`,
`VICTORY_GRASS_SHADOWS=0`, `VICTORY_SHADOW_EXTRAS=0`, `VICTORY_TESS_LOW=1`.

Pipelines whose root signatures have static samplers were never loaded from or stored in the host pipeline library,
because the driver keeps such samplers in a table of its own by the order a process first makes them, and a pipeline
loaded in another process read through other samplers (posterized colour grading, 2026-11-26). Since then
`pipeline::samplers` makes every static sampler in one order at the device's start in every process, which is the fix
the library's note asked for; the exclusion stayed. Every start compiled about 1,670 pipelines again. With them kept:
the first run stores them (library 196 MB), the second run's worst second 5.9 fps against 2.7, mean 13.49 against
13.08; colour grading and skin in the shots as before. The four engine patches (VIctory-Hydra's, verified against
1.0.2.1 like the others) turn off tree tessellation, grass shadows and alpha-tinted / particle shadows and set
tessellation and deep surface low: 13.57 against 13.08 fps, pictures alike. Both together, a control run: pictures
right, fps within the route's spread.

## 2026-11-30: the card's room for textures no longer counts frame generation twice; eviction follows the line

`apps/victory/src/play.rs` (`VICTORY_TEXTURE_ROOM_PERCENT` 86 with frame generation too, not 80; log pruning),
`crates/victory-gpu/src/resource.rs` (`slot_evict_settings`, `slot_lines`, `slot_plan_bytes`),
`crates/victory-gpu/src/host.rs` (the "sureVI memory" line counts copies let go and evicted).

The user's 25 minutes of mission 1 with FSR 3 frame generation: missing textures all along, characters black at the
cuts of cutscenes, drops. The log: "no room, new textures wait" from the third minute to the end, 4.3-4.5 GB weighed
against a line of 4.0-4.1 GB. With frame generation the launcher set the line to 80 % of the budget to leave its
memory free, but frame generation's resources are made with the swap chain, before the world, so the use the line is
weighed against holds them already: they were counted twice. Over the line, the sweep lets go of copies idle 1.5 s
(a character out of shot for a cut), and slot eviction worked on fixed lines of 85 and 75 % of the card's raw use,
which never falls when copies go (their texture blocks stay): it stood "on" the whole time. Now the line is 86 % with
or without frame generation, and without `VICTORY_SLOT_EVICT_PERCENT` eviction weighs the card as the queue does
(less the free part of the blocks) and starts 3 % of the budget over the queue's line, down to 5 % under it.

Driven run with frame generation on, same route, 430 s: "no room" in 8 of 80 lines against 70 of 79 (old lines forced
with `VICTORY_TEXTURE_ROOM_PERCENT=80`, `VICTORY_SLOT_EVICT_PERCENT=85`), slot-seconds due 374,735 against 541,790,
fps mean 13.08 against 12.32; shots of the cuts without black objects.

Also: the launcher keeps its ten newest logs, but sorted by name "surevi-play-" came before the older
"victory-nvidia-play-" logs, so each start deleted the newest of ours (the user's session log was gone by the next
start, and a driven run's before it was copied). The older names now go first.

## 2026-11-29: the texture pass's time per frame grows with the frame (on)

`crates/victory-gpu/src/draw.rs` (`texspk_share`, `frame_pass_cap`), `host.rs` (the pass line counts the runs whose
cap grew), `apps/victory/src/play.rs` (`VICTORY_TEXSPK_SHARE=10`).

At cutscene starts whole objects were black (a backyard scene: a shed, a couch, a bag, a head) until their textures
came up. The pass over textures picked by index had 6,700-9,000 slots due after each cut, and in every run each of
its stops (2,600-3,200 in five minutes) was at its time, none at its bytes: the launcher's 8 ms a frame
(`VICTORY_TEXSPK_PASS_MS`) was measured on an RTX 4090 at about 40 fps, a third of a frame, and at this laptop's 5-7
fps in mission 1 it is 3-5 % of one. Now with `VICTORY_TEXSPK_SHARE=<percent>` the frame's runs may take that share of
the last frame instead when it is more (twice the share with 1,024 slots due or more, at most 60 ms); at 25 fps and
up the 8 ms stays. Mission-1 driven run, same route, shots of the cuts: slot-seconds due 290,875 against 449,935
(and 391,095 / 423,285 in two more runs without it), loads with 1,000 or more due 15 against 18-20, fps mean 13.55
against 12.50-13.37; no black objects in the shots. `0` turns it off.

Also seen: the dark square on the water ahead of the boat (run vtex, 275 s) is not caught again in two runs that did
not reach the boat ride before their end; `VICTORY_WATER_LIGHT=0` (the water's tiled light left out) darkens all the
water instead, so it stays on.

## 2026-11-29: streamed textures whose ends are away are no longer passed over (from VIctory-Hydra)

`crates/victory-gpu/src/texture.rs` (`mapped_bytes`), after VIctory-Hydra 47c7e3b (itself after Vice-Tay 2a577f8, #365).

The user saw many black or missing textures, most in cutscenes. The texture queue showed thousands of slots due, the
oldest written 82 and up to 628 frames before, and "passed over unmapped" counted 17,033 in five minutes:
`mapped_bytes` answered "none" for a texture whose first and last pages were both away, but a streamed texture's
first resident mip can lie in the middle of its range, so such a texture was never uploaded. Now without its first
page the memory's regions are walked and the readable pages counted (guard and no-access pages not). Same scene:
"passed over unmapped" 13,331 against 17,033, slots due at the end 120 against 472; pictures unchanged where
nothing was missing. Texture unit tests pass.

Also tried and set aside: VIctory-Hydra's whole shader translator in place of ours (it builds with one function put
back, but its translations and our layer do not fit: a black screen with white blocks).

## 2026-11-29: the engine's quality settings patched lower at the start (ported from VIctory-Hydra; on)

`crates/victory-loader/src/engine.rs` and `patch.rs` (ported from ToLIManl/VIctory-Hydra 48f1022, GPL-3.0-or-later,
which took them from HSgod/ps5-fpsunlocker-gta6 and verified every site against `game_scarlett_master.exe` 1.0.2.1),
`apps/victory/src/run.rs` (applied before the title runs), `apps/victory/src/play.rs` (`SETTINGS`).

Research on what runs faster elsewhere (a short video showed "55 fps on an RTX 3060 12 GB"): that is VIctory-Hydra on a
desktop RTX 3060 12 GB with a Ryzen 5 5600X and 32 GB, about 22 fps rendered and 43-48 with FSR 3 frame generation
2x. One of its largest gains is patching the RAGE engine's own quality settings in the title's image in memory (the
game's files are untouched): world LOD scale, the small-object cull, the shadow atlas tier, volumetrics and
reflections, vehicle LOD, tree quality. Hydra measured 4,069 -> 2,369 draws a frame in the world. Each patch compares
the bytes first and is left out where they differ. All seven applied on this dump ("Done" in the window). In the
cutscene used for A/B (fixed camera, near) it changes little (11.3 against 11.6 fps); it is for the open world and the
shoot-outs, where the frame rate was lowest. Window pictures show no holes or missing objects.

## 2026-11-29: `VICTORY_WC_BAR` draws right now, but is slower (stays off)

`crates/victory-gpu/src/shadow.rs` (`Shadow::snapshot`, `copy_changed_mapped`, `placed_copy`).

Why it smeared faces: a refresh of a copy with two sides writes the CPU's side and sends up only what changed (by
dwords where shaders store), so what shaders wrote in the card's copy stays. A copy in mapped card memory has no
CPU's side to compare with (reading the mapping crosses the bus), so its refreshes wrote whole ranges of title memory
into it, over what shaders had written there (skinned vertices among them). Such a copy now keeps title memory's
bytes as last taken in the PC's memory (a snapshot) and writes into the mapping only the dwords the title changed;
a copy done at its place in a list updates the snapshot too.

Window pictures of the same cutscene moment: Lucia's face is right with it now. But the frame is slower on the same
scene: 6-9 fps where the run without it has 10-12, and a stall at the first load (the snapshots are made and
compared whole at first). So it stays off; what it saves on the card (no sends, hashes or compares for those
buffers) is not yet worth the CPU's compare against the snapshot.

## 2026-11-29: which of the two was it: `VICTORY_WC_BAR` (off); batched descriptor copies on again

Pictures of the game's window alone (`PrintWindow`, `runsb-tools\shots.ps1`) at the same moments of the same
scene (the user's save, mission 1, the cutscene with Lucia), one switch at a time: with `VICTORY_WC_BAR=1` Lucia's face
and hair are smeared over each other and square blocks lie on the picture; with `VICTORY_BATCH_DESCRIPTORS=1` the
picture is the same as without either (face, clothes, water, textures). So batched descriptor copies are on by default
again and `VICTORY_WC_BAR` stays off until what it breaks is found.

## 2026-11-29: Discord status (Rich Presence)

`apps/victory/src/discord.rs` (new), `apps/victory/src/main.rs`, `apps/victory/src/play.rs` (`KEPT`),
`crates/victory-gpu/src/lib.rs` (`current_fps`, from the caption's rate in `host.rs`).

A thread of the launcher's talks to the Discord desktop app over its local RPC pipe (`\\.\pipe\discord-ipc-N`;
no new crates): "GTA VI · Series S · DLSS Performance", the frame rate (with frame generation, both rates), the time
since the start, the project's picture and a button to the repository. Sent every 15 s when it changed; Discord
found again if it is closed or started late. It needs a Discord application id (README.md, Discord status); without
one it is off. Unit tests for the activity's JSON.

## 2026-11-29: `VICTORY_WC_BAR` and batched descriptor copies off again

The user played with both on and it was not playable: random flashes of light, faces distorted, textures on faces not
loading; before them it was fine. Both change what shaders see (where title buffers lie, the descriptors of a table),
so both are off again (`VICTORY_WC_BAR=0` in the launcher, `VICTORY_BATCH_DESCRIPTORS` on only with `=1`) until each is
looked at on screen alone. The driven route's counters said nothing of this: it has to be watched.

## 2026-11-29: write-combined title buffers live in card memory the CPU writes (off again)

`apps/victory/src/play.rs` (`SETTINGS`: `VICTORY_WC_BAR=1`), the base's `wc_bar` in `crates/victory-gpu/src/shadow.rs`.

The cost of this port is the traffic between the title's memory in the PC and copies of it on the card: every frame
the CPU copies what the title changed into a host copy in RAM, that goes up to the card's copy, shaders' writes are
hashed and compared there and the pieces that differ come back and are merged into title memory. The laptop's
RTX 3060 has a resizable BAR (`nvidia-smi`: BAR1 8,192 MiB, the whole 6 GB visible to the CPU) and the device offers
D3D12's GPU upload heaps (logged "card memory the CPU maps supported=true"). The base's `VICTORY_WC_BAR` uses them for
title buffers in write-combined memory (what the title's CPU writes and does not read back): one buffer in card
memory that the CPU maps, refreshes write into it directly, shaders read and write it there, and there is no RAM
side, no send, no hashes or compare, and nothing fetched (shader writes there stay on the card, as
`VICTORY_WC_NO_BACK`, on already, did for those buffers). It takes the room the two-sided copies took on the card.

Driven gameplay route: 3,393 buffers made so; two-sided copies 281 (about 3,700 before); fetched from the card
1.2 MB a frame (13 MB), compare passes 33-55 (about 350), copying back 8 ms (13-17), memory the card shares with the PC
5.9 GB (7.1-7.5), 13.1 fps mean at 2,288 draws. On in the launcher now; a device without upload heaps keeps the two
sides. To be watched on screen like every change of what shaders see.

## 2026-11-29: idle host lists destroyed when the commit runs short (on by default)

`crates/victory-gpu/src/list.rs` (`drop_idle_lists`), `crates/victory-gpu/src/residency.rs` (`drop_idle_lists_if_short`).

The user's own run crashed on skipping the second prison cutscene (the talk before leaving the prison): four
"a host command list did not reset (E_OUTOFMEMORY)", the commit gone with the reserve already given back. Where the
engine's private memory is (memory census of the driven runs, at their peak): 6-7 GB write-combined host copies of
title memory, 4-6.5 GB in regions of 1-16 MB growing during play, 2 GB of 16-256 MB, 2.6 GB of 256 MB and more; the
diagnostics line says "private bytes grew 5021 MB while lists were made" for 2,268 host lists made, 1,155 alive.
Each host list keeps the driver memory its largest recording needed, and up to 256 are kept idle on 16 GB PCs.

The commit watch now destroys every idle host list, with its command allocators, when the commit left and the
reserve still held together fall under 4 GB (at most every 2 s, logged): once the reserve is mostly given back and
the commit is still short. (A first cut that looked at the commit left alone fired every 2 s for whole runs, since
the reserve holds the commit low on purpose, and the lists were made anew each time.) Where the commit stays short
for a whole run (the reserve given back, under 4 GB left: so on the driven route), the drop also ran every 2 s; so
now the newest 32 idle lists stay, and the pool holds at most 32 until the commit is 1 GB above the line again
(`crate::residency::commit_short`). A load that needs lists again makes them
anew (the CPU cost the pool saves, for the frames of a load only). List unit tests pass.

## 2026-11-29: a table's descriptor copies in one call (off again)

`crates/victory-gpu/src/descriptor/host.rs` (`HostHeap::copy_listed`, `flush_listed`, `batch_descriptors`),
`crates/victory-gpu/src/draw.rs` (`FlushListed` in the making of a table's dynamic slots).

After the flight waits went, the submitting thread stood idle a third of the time and the next wall was our
translation of the title's lists: in an all-thread gameplay profile, binding (`draw::State::bind`) was 22 % of the
busy samples of the 20 busiest threads, and 40 % of binding was `HostHeap::make_listed`, which copies a view the list
made before into a table's dynamic slot with one `CopyDescriptorsSimple` call per slot (and one more for its raw
twin), much of it in NVIDIA's driver entry. Those copies are now noted and done in one `CopyDescriptors` call when
the table's slots are made (and before this thread's own descriptors are made anew for another recording, since
they are the copies' sources). The slots are the list's alone and the card reads them only after the submission, so
the order of writes is the same. `VICTORY_BATCH_DESCRIPTORS=1` turns it on. Descriptor unit tests pass.

Status: a release run with it on went the whole driven route (13.0 fps mean at 3,497 draws, against 10.9-11.2 at a
like load). The diagnostics run after it lost the device ~116 s after the start, at the load behind the skipped
cutscene (0x887A0004, "device removed after 10 submissions sent ahead"). Four more release runs with it on went the
whole route without one, and paired with a run without it on the same build: 11.2 fps against 8.6 (2,814 and
3,124 draws). On by default since; `VICTORY_BATCH_DESCRIPTORS=0` copies one by one.

## 2026-11-29: the window shows warnings and errors only when there is a log file

`crates/victory-core/src/logging.rs`, `apps/victory/src/play.rs` (`KEPT`: `VICTORY_LOG_CONSOLE`).

Every log line was written twice: to the log file and, with colours and synchronously, to the window. In the gameplay
CPU profile the window's copy took 4 % of the submitting thread (it logs dozens of lines a second), and a console
window is slower than the file. With a log file (as `victory play` always names one) the window now gets warnings and
errors only; the file keeps everything. `VICTORY_LOG_CONSOLE=info` (or another level) brings the window's lines back.

## 2026-11-29: constant fills no longer hold the submitting thread (on by default)

`crates/victory-gpu/src/host/card_steps.rs` (`placed_read_on_cpu`, `placed_ahead`, `PLACED_READERS`),
`apps/victory/src/play.rs` (`SETTINGS`).

The largest item of the submitting thread in gameplay (CPU profile on the driven route): 35 % of it waiting for
flights, because constant-buffer fills of 0x180-0x1e0 bytes land in the title's 174 MB heap, which "a view in a table"
declares written whole four times a frame. The card steps would do those fills behind the flights, but refused the
submission for a copy at its place in one of its lists (`BEHIND_PLACED`). The base's two answers to that were off:
`VICTORY_PLACED_READS` (a fill behind such a copy reads the copy's source on the card) and `VICTORY_PLACED_ORDER`
(the submission cut behind the copy). With them on, the refusal moved to `PLACED_READER`: a step on the CPU that reads
the copy's destination. The new counter (frame line "refused for what reads a copy at its place's destination") showed
that step to be a fill **ahead** of the copy in the submission. Such a step is to read the bytes as they were before
the copy, and title memory holds those as long as no flight writes the destination: `VICTORY_PLACED_AHEAD=1` lets it
be then. A fill ahead of the copy that is done on the card anyway (asked for, its memory can be given bytes there)
is let be even where flights write the destination: on the card it runs in front of all the lists and behind the
flights, after what they write and before the copy, which is what a step ahead of the copy is to read. (Those had
stayed: 0.07-0.14 a frame, each a wait of about 65 ms for every flight.)

Measured on the driven gameplay route: the wait for flights 5.0 ms a frame (19-46 ms before; title memory read 4.3 ms
against 19-41), the submitting thread's time in submissions 57 ms (75-100); with the fills on the card ahead of the
copy let be too, the wait is 0.0 ms (median) and no submission is refused. All three are launcher defaults now. Status: the unit tests of
`card_steps` pass; confirmation run with the defaults in `docs/measurements.md`; to be watched on screen (skin drawn
as noise was this code's failure once, runs d1/rel2b of 2026-11-27).

## 2026-11-29: MFG Unlocker loaded only with DLSS frame generation on or ready

`apps/victory/src/play.rs` (`prepare`: `VICTORY_MFG_UNLOCKER_DLL`).

The F1 menu's MFG UNLOCKER (a mod that lets DLSS frame generation run on RTX 20 and 30 cards) was loaded whenever it
was chosen, also with `--no-framegen-ready`, where frame generation is neither on nor ready and there is nothing to
unlock. In the gameplay CPU profile its present hooks took 3.7 % of the submitting thread. It is now loaded only when
`VICTORY_FRAMEGEN` is set (DLSS frame generation on, or ready to be switched on in the F1 menu). Launcher tests pass.

## 2026-11-29: a commit watch, a larger reserve and a higher target (on by default)

`crates/victory-gpu/src/residency.rs` (`start_commit_watch`, `release_reserve`, `RESERVE_FLOOR`),
`apps/victory/src/play.rs` (`grow_commit_for_title`).

A driven gameplay run (opening cutscene skipped, then a walk) crashed 37 s after the world appeared: the skip's load
took the commit from 6 to 1.6 GB left of a 38.5 GB limit between two looks at the reserve, an allocation of the
title's failed and it wrote through a null pointer (`0xc0000005 ... write 0x0`). The page file was 24,576 MB
initial, 32,768 MB at most: a page file grown ahead shrinks back to its initial size within about 90 s, so what
protects a load is the reserve, given back as the commit runs short, and that was looked at once a second (the
submissions' sweep) or when the texture pass sampled it.

Now: a thread of ours looks every 20 ms and gives the reserve back the moment the commit left falls under 3 GB
(was 2 GB); the reserve is 6 GB (was 3, `VICTORY_COMMIT_RESERVE_GB`); the target the page file is grown to before
the title starts is 46 GB (was 40, `VICTORY_COMMIT_TARGET_GB`), which a 32 GB maximum page file allows on 16 GB.
`VICTORY_COMMIT_WATCH=0` turns the thread off. On by default: it acts only when the commit is about to run out,
where the alternative is a crash. Status: five driven gameplay runs with the skip since, none crashed (peak commit
45.5 GB, the page file grown to 41.6 GB, five reserve releases in one run).

## 2026-11-28: narrow barriers for barrier groups of shader writes (switch, off by default)

`crates/victory-gpu/src/list/groups.rs` (`Scope`, `narrow`), `crates/victory-gpu/src/list.rs` (`group_sync`,
`record_narrow`, `List::other`), `crates/victory-gpu/src/list/thin.rs` (two more words a call), `Host::enhanced_barriers`
in `crates/victory-gpu/src/host/place.rs` (moved out of `wait_for_all`), the frame line in `host.rs`.

The legacy unordered access barrier on every resource is "every stage before every stage". A barrier group of the
title's names the stages it waits for and the stages that wait (`SyncBefore`, `SyncAfter`): compute shading before
pixel shading, compute before indirect arguments, and so on. With `VICTORY_GROUP_SYNC=1` a group whose barriers write
only through unordered access before them, read only buffers and shader resources after them, and name only shader
stages (and index input or indirect arguments after) is recorded as one enhanced global barrier with those stages
and `UNORDERED_ACCESS` before, so the driver need not drain work outside the named stages. Everything else keeps the
old barrier: copies, render targets or depth writes, unknown stages or bits, "all before all", groups not read, a
list that recorded anything other than the title's draws and dispatches since its last barrier (copies, clears,
fills, writes, work of ours: `List::other`, set in `host_list`, at close and reset), and devices without enhanced
barriers. The frame line counts narrow and old ones.

Status: unit tests for the scope and the narrowing in `list::groups`. **On the driven gameplay route the user saw
Lucia's face distorted** (skinning results drawn before they were finished): a narrow barrier misses an ordering the
translation relies on. Stays off; not to be used until that is found.

## 2026-11-28: barrier groups read for what they order (switch, off by default)

`crates/victory-gpu/src/list/groups.rs` (new), `crates/victory-gpu/src/list.rs` (`barrier_groups`, `recorded_groups`,
`group_access`), `crates/victory-gpu/src/list/thin.rs` (the stream keeps a word for what a call's groups order), the
frame line in `crates/victory-gpu/src/host.rs`.

The title's enhanced barriers (`Barrier(groups)`) were never read: every call became one unordered access barrier
on every resource, ~807 a frame, and counting what was recorded between them showed nearly all follow real shader
work (entry below). The groups say what they order: per barrier the accesses before and after. Each call is now
read at the call (the thin stream keeps one word, as the groups are the title's only during the call) into one of:
reads only before and after; texture barriers whose only writes before are render targets or depth (or a read
before and a target written after); a write ordered (unordered access, copy, resolve before, or a read before and a
write after of a buffer or of everything; COMMON counts as any access); not read (a type, count or bit this does not
know, split barriers). The frame line counts each kind. `VICTORY_GROUP_ACCESS=1` leaves out the barrier for calls
whose groups order reads only, which order no write. `=2` also for the render-target kind: the host moves a
texture to the state its use needs, but a shader that reads a target through the view heap is not seen by that, so
this may show a target before it is finished: to be looked at on screen. Off by default.

Status: unit tests for the reading (synthetic groups) in `list::groups`. Not run in the game yet: the next run's
frame line says how many calls are of each kind, and so what `=1` and `=2` can gain.

## 2026-11-28: barrier groups counted, and left out where they order nothing (switch, off by default)

`crates/victory-gpu/src/list.rs` (`barrier_groups`, `lean_barriers`, `List::quiet`), `crates/victory-gpu/src/draw.rs`
(`State::wrote`), the frame line in `crates/victory-gpu/src/host.rs`.

Nsight GPU Trace on the laptop: the card reaches 16 % of its SM throughput and its front end waits for the card to go
idle 36 % of the frame (689 times); the title's barrier groups are each recorded as an unordered access barrier on
every resource (~737 a frame). Each title list now remembers what was recorded since its last barrier group: a write
(dispatch, copy, fill, a draw whose shaders store, anything not classified), only draws whose shaders store nothing,
or nothing. The frame line counts the groups of each kind. `VICTORY_LEAN_BARRIERS=1` leaves out a group with nothing
recorded since the one before; `=2` also one with only non-storing draws since. The first group of a list is always
recorded. Off by default.

Status: built, `list::` unit tests pass (7). A/B with `=1`: 12.3 fps against 12.8 (noise); of ~807 groups a frame
~1 had nothing recorded since the one before and ~44 only non-storing draws (`docs/measurements.md`).

## 2026-11-28: render-target reserve follows the card's budget

`crates/victory-gpu/src/resource.rs`, `default_targets_reserve`.

The texture queue keeps room on the card for render targets that are not made yet:
`VICTORY_CARD_ROOM_FOR_TARGETS_MB`, 3,072 MB. That figure was sized for a 1440p Series X frame on cards with
10 GB or more. On the RTX 3060 Laptop (6 GB, budget about 5,200 MB, texture line about 4,700 MB) it held back
about half the card while the world loads. That is also when the game bakes its characters' skin from textures
picked by index. The first runs showed "no room, new textures wait" for the whole session, and character heads
were drawn without skin.

Budgets of 8 GiB or less now keep a fifth of the budget (at least 768 MiB) instead. Larger cards keep 3,072 MiB.
Setting the switch still overrides both.

Status: built and unit-tested on the laptop (`sure_vi_tests`, 1 passed). In the 2026-11-28 11:53 run character heads were drawn with skin again (seen by the user in the opening cutscene). The same run crashed on skipping the cutscene: see the measurements log.

## 2026-11-28: small textures placed at 4 KiB multiples by default

`apps/victory/src/play.rs`, `VICTORY_POOL_SMALL` in the launcher's settings, now `1` (the engine's own default).
The base launcher had set it to `0`.

With `VICTORY_POOL_STATS=1` on the RTX 3060 Laptop (Series S, the same gameplay scene of about 4,500 draws a
frame):

| | 64 KiB multiples (base) | 4 KiB multiples (sureVI) |
|---|---|---|
| Texture blocks | 45 (2,880 MB) | 35 (2,240 MB) |
| Held by textures | 1,837 MB for 14,953 textures | 1,292 MB for 16,316 textures |
| Small textures (≤ 64 KiB) | ~13,700 holding ~900 MB | 14,574 holding 161 MB |
| GPU time per frame | 340–390 ms | 47–66 ms |
| Frame rate | 2.2–2.5 fps | 9.3–10.8 fps |

On a 6 GB card the 64 KiB rounding pushed the card about 600 MB past its budget, and Windows moved resources to
system memory, where the GPU reads them over PCIe. Upstream kept 64 KiB after two device losses in the Belobug
fork, in 4 KiB-placed textures. None happened in the first 9 minutes of play here. `--set VICTORY_POOL_SMALL=0`
goes back if one does.

## 2026-11-28: memory ownership line in the log (diagnostic)

`crates/victory-gpu/src/host.rs`, `sure_vi_memory_line`; `crates/victory-gpu/src/pool.rs`, `block_counts`.

The engine now logs a `sureVI memory:` line every five seconds, in release builds too. It shows the host lists
(alive, never reset, made), the preludes, the list scratch chunks (and how many of them are spare), other list
uploads, staging blocks and texture blocks. The first reading in gameplay (run 132026) was: 1,445 host lists,
158 preludes, 132 MB of list scratch, 3 staging blocks (192 MB) and 34 texture blocks (2,176 MB on the card).
So the 4 MiB × ~700 regions (2.7 GB) and the 64 MiB × ~42 regions (2.6 GB) in the process are **not** scratch
or staging memory. The next suspects are the driver's command allocators (one per host list and prelude) and
the host copies of title memory in write-combined memory (6.8 GB). `tools/baseline.ps1` records the region
sizes (`memsizes.txt`, `memcensus.csv`).

## 2026-11-28: the page file grows before the title starts, with an emergency reserve

`crates/victory-gpu/src/residency.rs`: `grow_commit_limit`, `release_reserve_if_short`, `physical_memory_bytes`.
`apps/victory/src/play.rs`: `grow_commit_for_title`.

On PCs with less than 24 GB of RAM, `victory play` first asks Windows for a commit limit of 40 GB
(`VICTORY_COMMIT_TARGET_GB`; 0 turns it off). It does this by committing memory in 256 MiB pieces that are
never touched, so they use no physical memory. It keeps 3 GB of those pieces as an emergency reserve
(`VICTORY_COMMIT_RESERVE_GB`) and releases the rest. The reserve goes back the moment the commit left falls
under 2 GB, which leaves room for the burst of a scene load.

Why: the page file grew only while scenes loaded, and once it fell behind: E_OUTOFMEMORY at 34.6 GB of a 35.1 GB
limit when a cutscene was skipped. A first version that grew the page file and released everything was measured
on 2026-11-28 at 14:10: the limit went from 33.4 to 40.5 GB, then shrank back to 33.4 GB within 90 seconds. With
a fixed page file nothing can grow, and the launcher says so.

## 2026-11-28: back lists give up their host list when submitted

`crates/victory-gpu/src/list.rs` (`lazy_back`, `ensure_host`, `detach`, `detach_parts`) and
`crates/victory-gpu/src/list/thin.rs` (`back_list`).

With `VICTORY_THIN=1` (on in the launcher) the title's calls are translated into lists of ours ("back lists").
At each submission a back list used to receive a new host list at once: two command allocators and two D3D12
lists, left open. A back list stays with its recording until the title resets its own list, and the title keeps
a recording on every list it has. In gameplay on the reference laptop that was 1,485 host lists alive, about
1,200 of them fresh and never recorded into, and some 700 regions of 4 MiB (2.7 GB of commit) in the process.

Now a submitted back list keeps no host list; it gets one from the idle pool when it is used for the next
recording. `VICTORY_LAZY_BACKS=0` restores the old behaviour.

Why: run 160538 (DLSS Performance, 11 fps) ended with E_OUTOFMEMORY when a host list could not be reset during a
scene load at 7.5 minutes: 36.1 GB committed of a 37.3 GB limit, with the emergency reserve already used.

## 2026-11-28: names for the GitHub repository (https://github.com/PL-VIP/sureVI)

- The window title ends in `| sureVI <fps> fps ...` (`crates/victory-gpu/src/host.rs`; it said `VIctory-NVIDIA`).
- Play logs are `surevi-play-<date>-<time>-<pid>.log` (`apps/victory/src/play.rs`, `LOG_PREFIX`), the script launcher's
  `surevi-<date>-<time>.log`; the older names are still cleaned up. `.github/workflows/needs-logs.yml` asks for those names.
- `Cargo.toml` names the repository; `Play-sureVI.cmd` starts the game; `PrepareGit.cmd` checks the repository
  before a first commit (ignored files, binaries, paths of the machine, `cargo xtask policy`) and commits nothing.
- `.gitignore` also keeps `runs/`, logs, csv files and the game's own folder out of git. NVIDIA's and AMD's files
  were ignored already (`nvidia-sdk/`, `amd-sdk/`).
- Messages the engine prints or writes to the crash log start with `sureVI:` (they said `VIctory:`): panics,
  crash records, host GPU failures, the commit limit, unimplemented imports, profile and stack dumps, timer
  reports. Built on the laptop; the `thunks` unit tests pass.
