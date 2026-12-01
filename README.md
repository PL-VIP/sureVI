# sureVI

[Repository](https://github.com/PL-VIP/sureVI) · [Issues](https://github.com/PL-VIP/sureVI/issues) · [Plan](docs/PLAN.md) · [Changes](docs/CHANGES.md) · [Measurements](docs/measurements.md)

sureVI runs **your own** Xbox Series dump of Grand Theft Auto VI (build v1.0.2.1) natively on a Windows PC. The
target is an ordinary gaming laptop with a **6 GB GPU and 16 GB of RAM**, running at about what an Xbox Series S
delivers: a steady 30 fps from a 720p-class internal resolution, upscaled.

It is a port layer, not an emulator. The game's x86-64 code runs directly on the CPU. sureVI stands in for the
console's system libraries (kernel, XGameRuntime, D3D12.X, DirectStorage, audio, input), and it recompiles the
console's RDNA2 GPU programs into DXIL for the PC's Direct3D 12 driver.

> **No game files are included in this repository, and none ever will be.** You need your own legally obtained
> copy of the game. sureVI does not download, decrypt or unlock anything, and it does not get around any copy
> protection. NVIDIA's DLSS files and AMD's FidelityFX files are not included either: they are fetched on request
> from the vendors' own GitHub projects and kept out of git. sureVI is not affiliated with or endorsed by
> Rockstar Games, Take-Two, Microsoft, NVIDIA or AMD. See [docs/asset-policy.md](docs/asset-policy.md).

## Status

**Suspended on 2026-12-01.** Steady 20 fps on the reference laptop is out of reach, so work has stopped. The
measurements behind that call are in [docs/SUSPENDED.md](docs/SUSPENDED.md). The text below shows the state when work
stopped.

**Pre-alpha. It plays, at 8 to 16 fps on the reference laptop. The goal is 20 fps next, then 30.**

On the reference laptop (below), Series S profile, DLSS Performance (the scene is rendered at 540p and upscaled to
1080p), the opening of the game after the first cutscene:

| Situation | fps | Notes |
|---|---|---|
| Standing in the prison cell | 16 to 17 (median 16.4) | the card is 94 to 97 % busy: the limit is now the GPU |
| Walking, about 4,500 to 5,700 draws a frame | 8 to 13 | |
| 15 minutes, cutscene skipped, no crash | yes | the commit headroom is thin on 16 GB, see Laptop notes |

Every figure, with the build, the scene and how it was measured, is in [docs/measurements.md](docs/measurements.md).
What the base reaches on other hardware, from its own documentation:

| Machine | Profile | Result |
|---|---|---|
| RTX 5070 desktop, 64 GB | Series X, 1440p, DLSS Quality | 26–30 fps in the opening rooms |
| RTX 5070 Ti Laptop, 32 GB | Series X | ~2.5 fps median in the world; the CPU submission thread is the limit |
| RTX 3060 Ti 8 GB, 32 GB, no page file | Series S | crashed at 32 GB system commit; with a page file it ran, but the 3D view stayed black (VRAM budget) |

### What sureVI changed so far

The engine is the VIctory-NVIDIA tree (foxhound line) as of 2026-11-28. Changes are marked `sureVI:` in the code
and written up in [docs/CHANGES.md](docs/CHANGES.md):

- the VRAM kept back for render targets scales with the card's budget, so characters' heads and skin draw on a 6 GB card;
- small textures are packed in 4 KiB steps (`VICTORY_POOL_SMALL=1`): the same scene went from 2.4 to about 10 fps;
- before the game starts, the launcher grows the page file (commit limit) and keeps an emergency reserve for scene
  loads; fewer idle command lists are kept on 16 GB machines, and finished lists keep no host list;
- DLSS through NVIDIA Streamline works on the RTX 3060 Laptop (10 to 14 fps with it, against 6 to 9 without);
- the window title and log files say sureVI;
- tooling: `Baseline.cmd`, `DriveTest.cmd` (an unattended run with scripted keys), `RunTest.cmd`,
  `PrepareGit.cmd`, `FreeRam.cmd`, and a diagnostics build that times every GPU command.

## Reference machine

All sureVI measurements are made on one laptop unless stated otherwise:

| | |
|---|---|
| Model | Lenovo Legion 5 Pro 16ITH6H |
| CPU | Intel Core i7-11800H, 8 cores / 16 threads |
| GPU | NVIDIA GeForce RTX 3060 Laptop, **6 GB**, 130 W (Optimus, with Intel UHD), driver 581.29 |
| RAM | **16 GB**; the page file is managed by Windows (commit limit 30 to 40 GB) |
| OS | Windows 11 Home, build 26200 |
| Display | 2560×1600, 165 Hz |

## Requirements

- Windows 10 or 11 x64, a CPU with AVX2, an SSD.
- A Direct3D 12 GPU with Shader Model 6.6 and mesh shaders. NVIDIA RTX is the tested path (DLSS Super
  Resolution needs RTX 20 or later).
- [Git](https://git-scm.com/download/win) and [Rust](https://rustup.rs). The toolchain version is pinned in
  `rust-toolchain.toml`, and rustup fetches it.
- Visual Studio 2022 or its Build Tools, with "Desktop development with C++" (MSVC and a Windows SDK).
- Your own dump of the game's Xbox Series build v1.0.2.1: the folder with `MicrosoftGame.Config`, the `.rpf`
  archives and `game_scarlett_master.exe`.

## Folder layout

The game data must stay **outside** the repository. The tools refuse to write game-derived output inside it, and
`.gitignore` keeps game files, NVIDIA's and AMD's files, build output and local settings out of git.

```
Documents\sureVI\
  sureVI\                      this repository (git clone https://github.com/PL-VIP/sureVI.git)
  GtaFIies\GTA6.Xbox.v1.0.2.1  your dump (game_scarlett_master.exe goes here, beside MicrosoftGame.Config)
  runs\                        reports and logs (written by tools\baseline.ps1)
```

The default dump folder is the one above; every script takes another one (`-GameDir` or the first argument).

## Quick start

1. Clone the repository: `git clone https://github.com/PL-VIP/sureVI.git`
2. Double-click **`Get-NVIDIA-DLSS.cmd`** once (about 70 MB from NVIDIA's own GitHub project, under NVIDIA's
   licences). Without it the game still runs, with its own upscaler and slower.
3. Double-click **`Baseline.cmd`**. It asks one question at the start: whether Windows should run `victory.exe`
   on the NVIDIA GPU (needed on Optimus laptops). After that it runs unattended:
   - writes an environment report: CPU, RAM, page file, GPU, driver, VRAM, GPU scheduling and toolchain;
   - copies `game_scarlett_master.exe` beside the game data if it is not there yet;
   - builds the engine (`cargo build --release --locked -p victory`), which takes several minutes the first time;
   - takes an import census of the executable and translates every shader for 32-lane waves;
   - plays the game for 4 minutes in the Series S profile while it samples RAM commit and VRAM every 2 seconds,
     then closes it.

   Everything goes into `..\runs\baseline-<date>-<time>\`.
4. To play: double-click **`Play-sureVI.cmd`** (Series S, DLSS Performance), or run

   ```powershell
   .\target\release\victory.exe play ..\GtaFIies\GTA6.Xbox.v1.0.2.1\game_scarlett_master.exe --series-s --dlss performance
   ```

   F1 opens the settings menu and F3 the stats panel. The window title shows the frame rate.

`Baseline.cmd` accepts these options (they are passed to `tools\baseline.ps1`):

| Option | What it does |
|---|---|
| `-RunSeconds 600` | play longer before stopping |
| `-SkipBuild`, `-SkipShaders`, `-SkipRun` | leave a step out |
| `-Console series-x` | the Series X profile instead of Series S |
| `-Dlss performance` | the DLSS mode (`off`, `dlaa`, `quality`, `balanced`, `performance`) |
| `-GameDir D:\path` | another dump folder |

## Controls

Without a gamepad the keyboard drives a stand-in Xbox pad. A connected Xbox, DualShock 4 or DualSense pad is used
instead, automatically.

| Key | Pad |
|---|---|
| W A S D | left stick (move) |
| I J K L | right stick (camera) |
| Enter / Backspace | A / B |
| X / Y | X / Y |
| Z / C | left / right trigger |
| Q / E | left / right bumper |
| F / H | left / right stick click |
| Arrow keys | D-pad |
| Esc / Tab | Menu / View |
| F1 / F3 | sureVI settings menu / stats panel |

Keys are placed by position, so they are the same on every keyboard layout.

## Testing without sitting at the keyboard

`DriveTest.cmd` builds, then plays 15 minutes while reading key presses from `..\runs\keys.txt` as the file grows
(lines like `Enter 0.2 5`: key, seconds held, seconds to wait) and engine switches from `..\runs\switches.txt` (one
`NAME=VALUE` per line, plus `DLSS=performance` and `FEATURES=diagnostics`). `RunTest.cmd` runs the unit tests and
a 10-minute run. `PrepareGit.cmd` checks the repository before a commit (below).

## Discord status

While the game runs, sureVI can show a Discord status: "GTA VI · Series S · DLSS Performance", the frame rate (updated
every 15 seconds), the time played and a **sureVI on GitHub** button. Discord shows a status only for an application
registered on your account, once:

1. Open the [Discord Developer Portal](https://discord.com/developers/applications), **New Application**, name it
   `sureVI` (Discord shows it as "Playing sureVI").
2. Copy its **Application ID** (General Information).
3. Put it alone in `%LOCALAPPDATA%\victory\discord-app-id.txt`, or set `VICTORY_DISCORD_APP_ID`.

Discord must be running (the desktop app). Without an id the launcher says so in one line and does nothing else.

## Laptop notes

- **Optimus.** Windows may give the game the Intel GPU. Choose *High performance* for `victory.exe` under
  Settings → System → Display → Graphics, or let `Baseline.cmd` set it. On Legion laptops the dGPU-only mode
  (Vantage → GPU Working Mode) also works.
- **Memory.** The engine commits 34 to 36 GB at a scene load, more than 16 GB of RAM, so it lives on the page
  file. `victory play` grows it before the game starts, but Windows shrinks it again after a few minutes, and a
  scene load that finds the commit limit used up closes the game (Event Viewer, System log,
  Resource-Exhaustion-Detector event 2004). The safe setting is a fixed page file of 24 GB at the least (System →
  About → Advanced system settings → Performance → Advanced → Virtual memory). Close other programs before
  playing; `FreeRam.cmd` closes the usual ones (browsers, launchers, chat). See
  [docs/windows-memory.md](docs/windows-memory.md).
- **Power.** Plug the laptop in and use the performance power mode. On battery the RTX 3060 Laptop runs far below
  its rated power.

## Logs and issues

The play log is `%LOCALAPPDATA%\victory\logs\surevi-play-<date>-<time>-<number>.log` (the window shows its path at
the start) and the crash log is `%LOCALAPPDATA%\VIctory\data\7952987A\crashes.log`. Attach both to an
[issue](https://github.com/PL-VIP/sureVI/issues), with your GPU, driver, RAM and page-file size. The logs name
files and shader hashes, not game content.

## How it works

| Crate | Role |
|---|---|
| `victory-loader` | maps and binds the game executable; runs its x86-64 code natively |
| `victory-hle` | our implementations of the console's system libraries |
| `victory-gpu` | D3D12.X objects, command lists and console GPU memory, mapped onto PC Direct3D 12 |
| `victory-shader` | RDNA2 (GFX10) machine code to DXIL |
| `victory-formats` | console texture tiling, BCPack, XMA audio |
| `victory-game` | game-specific formats and hooks |
| `apps/victory` | the `victory.exe` command line and launcher |

The crates keep their upstream `victory-*` names on purpose, so that fixes from VIctory, foxhound and other forks
can still be merged without renaming every path. More detail: [docs/architecture.md](docs/architecture.md).

## Contributing

- Code comments, commit messages and docs in the repository are in English.
- Never commit anything from the game: files, dumps, shader dumps, extracted data, screenshots or logs that
  contain game data. Never commit NVIDIA's or AMD's files either. `cargo xtask policy` checks this, and
  `cargo xtask install-hooks` makes it run on every commit.
- Before a first commit, `PrepareGit.cmd` runs `git init`, adds the remote, checks what is ignored and what
  would be added, and runs the policy check. It commits and pushes nothing.
- Every performance claim names the machine, the build, the profile, the scene and how it was measured, and gives
  medians rather than means.

## Credits

sureVI stands on other people's work, and the history of each piece is kept upstream:

- **[VIctory](https://github.com/Marvisak/VIctory)** by Marvisak and contributors: the loader, the runtime
  services, the Direct3D 12 back end and the shader recompiler.
- **[VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA)** by trustno1-coder, and
  **[foxhound](https://github.com/readmet3xt-lab/foxhound)** by readmet3xt-lab: the tree sureVI starts from (the
  NVIDIA path, DLSS, the F1 menu, the stats panel).
- **[fxceless/victory-fork](https://github.com/fxceless/victory-fork)**,
  **[DexNom/VIctory](https://github.com/DexNom/VIctory)**,
  **[Belobug/VIctory-Belobug-AMD](https://github.com/Belobug/VIctory-Belobug-AMD)**,
  **[codec-d/cool_fox](https://github.com/codec-d/cool_fox)**,
  **[avatarmanz/VIctory-7900XTX](https://github.com/avatarmanz/VIctory-7900XTX)** and the others their READMEs name.
- **[Kelvaroq](https://github.com/stellarr-studio/kelvaroq)** (Stellarr Studio) and **[XCL](https://github.com/xcl-dev/xcl)**
  are read for their measurements and design (GPU-resident title memory, wave64 on wave32). No code is taken from
  them unless its license allows it and the commit says so.
- NVIDIA Streamline, DLSS and Reflex belong to NVIDIA, and AMD FidelityFX to AMD. They are downloaded on request
  from [NVIDIA-RTX/Streamline](https://github.com/NVIDIA-RTX/Streamline) and
  [GPUOpen-LibrariesAndSDKs/FidelityFX-SDK](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK) into
  `nvidia-sdk\` and `amd-sdk\`, which git ignores, and are loaded at run time.

The upstream README is kept as [docs/README-victory-nvidia.md](docs/README-victory-nvidia.md).

## License

GPL-3.0-or-later, as VIctory. See [LICENSE](LICENSE). The one file it does not cover is named in
[docs/asset-policy.md](docs/asset-policy.md).
