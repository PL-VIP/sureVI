# sureVI changes to the base engine

The base is the VIctory-NVIDIA tree as of 2026-11-28. Every change sureVI makes to the engine's code is listed
here, newest first, with the reason and how it was measured. Comments in the code mark them with `sureVI:`.

## 2026-11-29: a table's descriptor copies in one call (switch, off by default)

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
cutscene (0x887A0004, "device removed after 10 submissions sent ahead"). A device loss was seen once before in an
unrelated experiment, and wrong descriptors could also cause one; until that is told apart it stays **off**.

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
