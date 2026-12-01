# Why sureVI is suspended

Written 2026-12-01. Last engine commit: f871940.

The owner's bar for "playable" is a steady 20 fps anywhere in the game, rendered (not counting frame generation).
On the reference laptop (RTX 3060 Laptop 6 GB, i7-11800H, 16 GB RAM) that bar cannot be reached, so work has
stopped. The code stays as it is. It builds and plays, and anyone can pick it up again.

## What the game runs at

The figures come from the owner's 39-minute free-play session on 2026-11-30 (`runs/user-1931`, not in git). They
are taken from the 5-second stats lines and weighted by time, with menus and loading left out.

| | Rendered fps |
|---|---|
| Median | 7.6 |
| 5th percentile | 3.7 |
| Share of time at or above 20 fps | 5 % |
| Share of time at or above 6 fps | 78 % |

| Minutes into the session | Mean fps | Layer preparing (CPU), ms/frame | GPU, ms/frame |
|---|---|---|---|
| 0–10 | 12.8 | 60 | 9 |
| 10–20 | 8.1 | 44 | 39 |
| 20–30 | 6.6 | 55 | 43 |
| 30–40 | 6.1 | 71 | 52 |

The session got slower as it went and ended in the title's fatal "Unsignaled CrossQueueBarrier" error. Over that
time the machine ran out of RAM: available memory fell to 0.3–1.4 GB, the process's private memory was about
20 GB, and it paged heavily.

The driven test route (mostly cutscenes) has a median of about 13.9 fps. That figure is better than free play and
should not be read as the game's speed.

## What 20 fps would need

A steady 20 fps means every frame takes at most 50 ms. A free-play frame takes about 150 ms today, and the
layer's own preparation work on the CPU already takes 44–71 ms of that. Reaching 20 fps would therefore need
about 3× on the average frame and about 10× on the worst seconds.

The levers that are measured or estimated add up to far less:

| Lever | Gain |
|---|---|
| Skipping GPU barriers (5edba6d, measured) | 1–5 % |
| Async compute queue (estimated from title queue time) | up to ~10 %, high risk |
| Hydra's Max-FPS cuts (f871940; Hydra reports +38 % in free play) | not measurable on the driven route |
| All of these together, best case | about +50 % |

## Why the gap is structural

- The console has one memory shared by the CPU and the GPU. On the PC, title memory lives in system RAM and the
  GPU needs its own copies: in the vmem census these were 3.6 GB of host copies and 2.8 GB of windows. The game's
  own write-combined memory and heaps add about 7 GB. All of this does not fit in 16 GB RAM plus 6 GB VRAM
  without paging.
- Keeping those copies current is the "preparing" time above. This work does not exist on the console.
- Other forks do no better. Hydra reaches 21.5 fps on average (not steady) on a desktop with a Ryzen 5 5600X,
  a 12 GB RTX 3060 and 32 GB RAM, with heavy quality cuts. XyVI, on the same laptop GPU with 32 GB RAM,
  reports 2.7–9.2 fps in heavy story scenes.

## If work resumes

- Upgrading to 32 GB RAM should stop the slowdown over time and the crash after about 40 minutes. It would not
  reach 20 fps. The free-play estimate is 10–13 fps, which is not measured.
- Start from the open leads in [PLAN.md](PLAN.md) and [CHANGES.md](CHANGES.md): Hydra's Max-FPS cuts measured in
  free play, buffer copies (0.8 GB), when windows are let go, and the long-session stall.
- To measure free play, use the 5-second `victory_gpu::host: N fps` stats lines weighted by time, not the driven
  route.
