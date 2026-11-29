# sureVI baseline: an environment report, a build, a shader translation pass and a short timed run of the
# game, all written to ..\runs\baseline-<date>-<time>\ (outside the repository, as the asset policy requires).
#
#   .\tools\baseline.ps1                      everything, Series S profile, 240 s of play
#   .\tools\baseline.ps1 -RunSeconds 600      play longer
#   .\tools\baseline.ps1 -SkipBuild -SkipShaders
#   .\tools\baseline.ps1 -Console series-x
#
# Windows PowerShell 5.1 compatible. Run it from a normal (not administrator) window; Baseline.cmd does that.
param(
    [int]$RunSeconds = 240,
    [switch]$SkipBuild,
    [switch]$SkipShaders,
    [switch]$SkipRun,
    [ValidateSet('series-s', 'series-x')][string]$Console = 'series-s',
    [string]$GameDir = '',
    # Extra engine switches for the timed run, 'NAME=VALUE;NAME=VALUE' (passed as --set).
    [string]$Switches = '',
    # The launcher's --dlss: off (the title's own upscaler), dlaa, quality, balanced or performance.
    [string]$Dlss = 'off',
    # A short label for the run folder, e.g. 'targets-reserve'.
    [string]$Label = '',
    # Unit tests to run after the build (a cargo test name filter, e.g. 'sure_vi'); empty: none.
    [string]$TestFilter = '',
    # Drive the game without a person: the engine reads keys appended to this file while it runs
    # (VICTORY_KEYS_FILE; lines like 'Enter', 'Enter 0.2 5', 'W 3').
    [string]$KeysFile = '',
    # Another victory.exe to run (e.g. a diagnostics build in target-dev\diag); the build step is then skipped.
    [string]$VictoryExe = '',
    # Launcher options in place of the default '--no-framegen-ready', e.g. '--framegen 2 --fg-type fsr'.
    [string]$PlayExtra = ''
)

$ErrorActionPreference = 'Continue'
$repo = Split-Path $PSScriptRoot -Parent          # ...\sureVI\sureVI
$root = Split-Path $repo -Parent                  # ...\sureVI
if (-not $GameDir) { $GameDir = Join-Path $root 'GtaFIies\GTA6.Xbox.v1.0.2.1' }
$baseSource = Join-Path $root 'references\trustno1-coder__VIctory-NVIDIA\trustno1-coder__VIctory-NVIDIA'
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$name = if ($Label) { "run-$stamp-$Label" } else { "baseline-$stamp" }
$out = Join-Path $root "runs\$name"
New-Item -ItemType Directory -Force -Path $out | Out-Null
Start-Transcript -Path (Join-Path $out 'baseline.txt') | Out-Null

# Steps append one line each to summary.txt: the file to read first.
$summaryFile = Join-Path $out 'summary.txt'
function Note([string]$line) {
    Write-Host $line -ForegroundColor Cyan
    Add-Content -LiteralPath $summaryFile -Value $line
}
function Section([string]$title) {
    Write-Host ''
    Write-Host "=== $title ===" -ForegroundColor Yellow
}
# Committed memory of a process by region kind, read with VirtualQueryEx: private regions by size
# class, mapped sections (title memory is section-backed) and images. For finding what fills RAM.
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class SureMemCensus {
    [StructLayout(LayoutKind.Sequential)]
    public struct MBI { public IntPtr BaseAddress; public IntPtr AllocationBase; public uint AllocationProtect;
        public ushort PartitionId; public IntPtr RegionSize; public uint State; public uint Protect; public uint Type; }
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, int pid);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    [DllImport("kernel32.dll")] static extern IntPtr VirtualQueryEx(IntPtr p, IntPtr addr, out MBI info, IntPtr len);
    // [private <1M, private 1-16M, private 16-256M, private >=256M, private write-combine, mapped, image] in bytes
    public static long[] Census(int pid) {
        long[] r = new long[7];
        IntPtr h = OpenProcess(0x0400 | 0x0010, false, pid);
        if (h == IntPtr.Zero) return r;
        try {
            long addr = 0; MBI m;
            while (VirtualQueryEx(h, new IntPtr(addr), out m, new IntPtr(Marshal.SizeOf(typeof(MBI)))) != IntPtr.Zero) {
                long size = m.RegionSize.ToInt64();
                if (m.State == 0x1000) {
                    if (m.Type == 0x20000) {
                        if ((m.Protect & 0x400) != 0) r[4] += size;
                        else if (size < (1L << 20)) r[0] += size;
                        else if (size < (16L << 20)) r[1] += size;
                        else if (size < (256L << 20)) r[2] += size;
                        else r[3] += size;
                    } else if (m.Type == 0x40000) r[5] += size;
                    else if (m.Type == 0x1000000) r[6] += size;
                }
                long next = m.BaseAddress.ToInt64() + size;
                if (next <= addr) break;
                addr = next;
            }
        } finally { CloseHandle(h); }
        return r;
    }
    // The most common exact sizes of committed private regions from 1 MiB up: "MiB x count = GiB" by total, largest first.
    public static string Sizes(int pid, int top) {
        var bySize = new System.Collections.Generic.Dictionary<long, long>();
        IntPtr h = OpenProcess(0x0400 | 0x0010, false, pid);
        if (h == IntPtr.Zero) return "";
        try {
            long addr = 0; MBI m;
            while (VirtualQueryEx(h, new IntPtr(addr), out m, new IntPtr(Marshal.SizeOf(typeof(MBI)))) != IntPtr.Zero) {
                long size = m.RegionSize.ToInt64();
                if (m.State == 0x1000 && m.Type == 0x20000 && size >= (1L << 20)) {
                    long n; bySize.TryGetValue(size, out n); bySize[size] = n + 1;
                }
                long next = m.BaseAddress.ToInt64() + size;
                if (next <= addr) break;
                addr = next;
            }
        } finally { CloseHandle(h); }
        var list = new System.Collections.Generic.List<long>(bySize.Keys);
        list.Sort((a, b) => (b * bySize[b]).CompareTo(a * bySize[a]));
        var sb = new System.Text.StringBuilder();
        for (int i = 0; i < Math.Min(top, list.Count); i++) {
            long sz = list[i];
            sb.AppendFormat(System.Globalization.CultureInfo.InvariantCulture, "{0:F2} MiB x {1} = {2:F2} GiB; ",
                sz / 1048576.0, bySize[sz], sz * bySize[sz] / 1073741824.0);
        }
        return sb.ToString();
    }
}
"@
# Runs a program with its output in <log> (stdout) and <log>.err (stderr); returns its exit code.
function Invoke-Logged([string]$file, [string[]]$arguments, [string]$log) {
    $p = Start-Process -FilePath $file -ArgumentList $arguments -WorkingDirectory $repo -NoNewWindow -PassThru `
        -RedirectStandardOutput $log -RedirectStandardError "$log.err"
    $null = $p.Handle   # keeps the handle so ExitCode is readable after the wait
    $p.WaitForExit()
    return $p.ExitCode
}

Note "sureVI baseline $stamp"
Note "repo: $repo"
Note "game: $GameDir"

# ---------------------------------------------------------------------------------------------------------------
Section 'GPU preference'
# Optimus: Windows picks the GPU per program path. GpuPreference=2 is "High performance" in Settings > Display >
# Graphics; it only affects victory.exe at this path and can be removed there. Asked first, so that the rest of the
# script runs unattended.
$victory = if ($VictoryExe) { (Resolve-Path $VictoryExe).Path } else { Join-Path $repo 'target\release\victory.exe' }
if ($VictoryExe) { $SkipBuild = [switch]$true }
$prefKey ='HKCU:\Software\Microsoft\DirectX\UserGpuPreferences'
$current = (Get-ItemProperty -Path $prefKey -Name $victory -ErrorAction SilentlyContinue).$victory
if ($current -ne 'GpuPreference=2;') {
    $answer = Read-Host 'Set Windows to run victory.exe on the high-performance (NVIDIA) GPU? [Y/n]'
    if ($answer -eq '' -or $answer -match '^[yYtT]') {
        if (-not (Test-Path $prefKey)) { New-Item -Path $prefKey -Force | Out-Null }
        New-ItemProperty -Path $prefKey -Name $victory -Value 'GpuPreference=2;' -PropertyType String -Force | Out-Null
        Note 'gpu preference: victory.exe set to high performance'
    } else {
        Note 'gpu preference: left unchanged'
    }
} else {
    Note 'gpu preference: already high performance'
}

# ---------------------------------------------------------------------------------------------------------------
Section 'Engine sources'
# The repository holds only sureVI's own files until the base tree is filled in. Copy the VIctory-NVIDIA tree once,
# without overwriting anything already here (robocopy /XC /XN /XO skips files that exist on both sides).
if (-not (Test-Path (Join-Path $repo 'crates\victory-gpu\src\lib.rs'))) {
    if (-not (Test-Path $baseSource)) {
        Note "FAIL: base sources not found at $baseSource"
    } else {
        robocopy $baseSource $repo /E /XC /XN /XO /NFL /NDL /NJH /NJS /NP | Out-Null
        $upstreamReadme = Join-Path $baseSource 'README.md'
        $keptReadme = Join-Path $repo 'docs\README-victory-nvidia.md'
        if (-not (Test-Path $keptReadme)) { Copy-Item -LiteralPath $upstreamReadme -Destination $keptReadme }
        Note 'sources: base tree copied from references (existing sureVI files kept)'
    }
} else {
    Note 'sources: already present'
}

# ---------------------------------------------------------------------------------------------------------------
Section 'Environment'
$cs = Get-CimInstance Win32_ComputerSystem
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
$os = Get-CimInstance Win32_OperatingSystem
$mem = Get-CimInstance Win32_PerfFormattedData_PerfOS_Memory
Note ("machine: {0} {1}" -f $cs.Manufacturer, $cs.Model)
Note ("cpu: {0} ({1} cores / {2} threads)" -f $cpu.Name.Trim(), $cpu.NumberOfCores, $cpu.NumberOfLogicalProcessors)
Note ("ram: {0:N1} GB" -f ($cs.TotalPhysicalMemory / 1GB))
Note ("os: {0} build {1}" -f $os.Caption, $os.BuildNumber)
Note ("commit: {0:N1} GB used of {1:N1} GB limit" -f ($mem.CommittedBytes / 1GB), ($mem.CommitLimit / 1GB))
foreach ($pf in Get-CimInstance Win32_PageFileUsage) {
    Note ("page file: {0}, {1} MB allocated, peak use {2} MB" -f $pf.Name, $pf.AllocatedBaseSize, $pf.PeakUsage)
}
$autoPf = (Get-CimInstance Win32_ComputerSystem).AutomaticManagedPagefile
Note "page file managed by Windows: $autoPf"
$c = Get-PSDrive -Name C
Note ("disk C: {0:N0} GB free" -f ($c.Free / 1GB))

foreach ($gpu in Get-CimInstance Win32_VideoController) {
    Note ("adapter: {0}, driver {1}" -f $gpu.Name, $gpu.DriverVersion)
}
$smi = Get-Command nvidia-smi -ErrorAction SilentlyContinue
if ($smi) {
    $q = & nvidia-smi --query-gpu=name,memory.total,driver_version,power.max_limit,pcie.link.gen.max,pcie.link.width.max --format=csv,noheader 2>$null
    Note "nvidia-smi: $q"
} else {
    Note 'nvidia-smi: not found'
}
$hags = (Get-ItemProperty -Path 'HKLM:\SYSTEM\CurrentControlSet\Control\GraphicsDrivers' -Name HwSchMode -ErrorAction SilentlyContinue).HwSchMode
Note ("hardware-accelerated GPU scheduling: {0}" -f $(if ($hags -eq 2) { 'on' } elseif ($hags -eq 1) { 'off' } else { 'unknown' }))
$power = (powercfg /getactivescheme) 2>$null
Note "power scheme: $power"
$battery = Get-CimInstance Win32_Battery -ErrorAction SilentlyContinue
if ($battery) { Note ("battery: status {0} (2 = on AC power)" -f $battery.BatteryStatus) }

# Toolchain
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if (-not (Get-Command cargo -ErrorAction SilentlyContinue) -and (Test-Path $cargoBin)) { $env:Path = "$cargoBin;$env:Path" }
$cargo = Get-Command cargo -ErrorAction SilentlyContinue
if ($cargo) {
    Push-Location $repo
    Note ("rustc: {0}" -f ((& rustc --version) 2>&1))
    Pop-Location
} else {
    Note 'FAIL: cargo not found (install Rust from https://rustup.rs)'
}
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
if (Test-Path $vswhere) {
    $vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    Note ("msvc: {0}" -f $(if ($vs) { $vs } else { 'MISSING (Desktop development with C++)' }))
} else {
    Note 'msvc: vswhere not found'
}
$kits = "${env:ProgramFiles(x86)}\Windows Kits\10\bin"
if (Test-Path $kits) {
    $sdks = Get-ChildItem $kits -Directory | Where-Object { $_.Name -match '^10\.' } | Sort-Object Name
    Note ("windows sdk: {0}" -f (($sdks | ForEach-Object { $_.Name }) -join ', '))
    $dxc = $sdks | ForEach-Object { Join-Path $_.FullName 'x64\dxcompiler.dll' } | Where-Object { Test-Path $_ } | Select-Object -Last 1
    if ($dxc) { Note ("dxc: {0} ({1})" -f $dxc, (Get-Item $dxc).VersionInfo.FileVersion) }
} else {
    Note 'windows sdk: not found'
}

# ---------------------------------------------------------------------------------------------------------------
Section 'Game folder'
$exe = Join-Path $GameDir 'game_scarlett_master.exe'
$separateExe = Join-Path $root 'GtaFIies\executable\game_scarlett_master.exe'
if (-not (Test-Path $exe) -and (Test-Path $separateExe)) {
    # The loader expects the executable beside MicrosoftGame.Config and the archives, as on the console.
    Copy-Item -LiteralPath $separateExe -Destination $exe
    Note "game: copied game_scarlett_master.exe into $GameDir"
}
if (Test-Path $exe) {
    Note ("game exe: {0:N0} bytes, sha256 {1}" -f (Get-Item $exe).Length, (Get-FileHash -Algorithm SHA256 $exe).Hash)
} else {
    Note "FAIL: $exe not found"
}
$config = Join-Path $GameDir 'MicrosoftGame.Config'
if (Test-Path $config) {
    $identity = Select-String -LiteralPath $config -Pattern 'Identity Name' | Select-Object -First 1
    Note ("identity: {0}" -f $identity.Line.Trim())
}
$gameBytes = (Get-ChildItem $GameDir -Recurse -File | Measure-Object -Property Length -Sum).Sum
Note ("game data: {0:N1} GB" -f ($gameBytes / 1GB))

# victory.toml points the tools at the dump. It is git-ignored.
$toml = Join-Path $repo 'victory.toml'
if (-not (Test-Path $toml)) {
    $escaped = $GameDir.Replace("'", "''")
    Set-Content -LiteralPath $toml -Encoding UTF8 -Value @("[paths]", "game_dir = '$escaped'", "test_titles = []")
    Note 'config: victory.toml written'
}

# ---------------------------------------------------------------------------------------------------------------
Section 'Build'
if (-not $SkipBuild -and $cargo) {
    # The toolchain pinned in rust-toolchain.toml; newer rustup versions do not always install it on first use.
    $rustup = Join-Path (Split-Path $cargo.Source -Parent) 'rustup.exe'
    if (Test-Path $rustup) {
        $code = Invoke-Logged $rustup @('toolchain', 'install') (Join-Path $out 'rustup.txt')
        Note "rustup toolchain install: exit $code"
    }
    Write-Host 'Building (several minutes the first time; cargo prints to build.txt.err)...'
    $buildArgs = @('build', '--release', '--locked', '-p', 'victory')
    # A 'FEATURES=diagnostics' line in ..\runs\switches.txt builds the diagnostics build (per-pass GPU timing with
    # VICTORY_GPU_TIMING=1). It goes to the same path, so the GPU preference set for victory.exe still applies;
    # the next run without the line rebuilds the plain one.
    $featureFile = Join-Path $root 'runs\switches.txt'
    if ($KeysFile -and (Test-Path $featureFile)) {
        $featureLine = (Get-Content -LiteralPath $featureFile) | Where-Object { $_ -match '^\s*FEATURES=' } | Select-Object -First 1
        if ($featureLine) {
            $features = ($featureLine -split '=', 2)[1].Trim()
            $buildArgs += @('--features', $features)
            Note "build features: $features"
        }
    }
    $t = Measure-Command { $script:code = Invoke-Logged $cargo.Source $buildArgs (Join-Path $out 'build.txt') }
    Note ("build: exit {0} in {1:N0} s" -f $script:code, $t.TotalSeconds)
    if ($script:code -ne 0) {
        Get-Content (Join-Path $out 'build.txt.err') -Tail 40 | ForEach-Object { Write-Host $_ }
        # An old victory.exe would be measured as if it were the new code: stop here.
        Note 'build failed: no run with the previous victory.exe'
        Stop-Transcript | Out-Null
        exit 1
    }
}
if ($TestFilter -and $cargo) {
    Write-Host "Unit tests matching '$TestFilter'..."
    $code = Invoke-Logged $cargo.Source @('test', '--release', '--locked', '-p', 'victory-gpu', '--lib', $TestFilter) (Join-Path $out 'tests.txt')
    $result = Select-String -LiteralPath (Join-Path $out 'tests.txt') -Pattern '^test result' | Select-Object -Last 1
    Note ("tests '{0}': exit {1} {2}" -f $TestFilter, $code, $(if ($result) { $result.Line } else { '' }))
    if ($code -ne 0) { Get-Content (Join-Path $out 'tests.txt.err') -Tail 30 | ForEach-Object { Write-Host $_ } }
}
$haveVictory = Test-Path $victory
Note "victory.exe present: $haveVictory"

# ---------------------------------------------------------------------------------------------------------------
Section 'Census and shaders'
if ($haveVictory -and (Test-Path $exe)) {
    $null = Invoke-Logged $victory @('inspect', "`"$exe`"") (Join-Path $out 'inspect.txt')
    $code = Invoke-Logged $victory @('census', "`"$GameDir`"", '--missing') (Join-Path $out 'census.txt')
    Note "census: exit $code"
    $null = Invoke-Logged $victory @('config') (Join-Path $out 'config.txt')
    if (-not $SkipShaders) {
        # NVIDIA runs 32-lane waves; the translation depends on it.
        $env:VICTORY_HOST_WAVE = '32'
        Write-Host 'Translating every shader (a few minutes)...'
        $t = Measure-Command { $script:code = Invoke-Logged $victory @('shaders', "`"$GameDir`"") (Join-Path $out 'shaders.txt') }
        Note ("shaders: exit {0} in {1:N0} s" -f $script:code, $t.TotalSeconds)
        Get-Content (Join-Path $out 'shaders.txt'), (Join-Path $out 'shaders.txt.err') -Tail 15 | ForEach-Object { Add-Content -LiteralPath $summaryFile -Value "  $_" }
        Remove-Item Env:\VICTORY_HOST_WAVE
    }
}

# ---------------------------------------------------------------------------------------------------------------
Section 'Timed run'
if ($haveVictory -and (Test-Path $exe) -and -not $SkipRun) {
    $logs = Join-Path $env:LOCALAPPDATA 'victory\logs'
    $runStart = Get-Date
    $playArgs = @('play', "`"$exe`"", '--dlss', $Dlss, '--fps', '1000') + $(if ($PlayExtra) { $PlayExtra -split ' ' } else { @('--no-framegen-ready') }) + @('--set', 'VICTORY_WARMUP_RESTART=0')
    if ($Console -eq 'series-s') { $playArgs += '--series-s' }
    # Without -Switches, a driven run takes them from ..\runs\switches.txt (one NAME=VALUE a line), so that an
    # experiment can be set up without a command line.
    $switchFile = Join-Path $root 'runs\switches.txt'
    if (-not $Switches -and $KeysFile -and (Test-Path $switchFile)) {
        $Switches = ((Get-Content -LiteralPath $switchFile) | Where-Object { $_ -match '^\s*VICTORY_' }) -join ';'
        $dlssLine = (Get-Content -LiteralPath $switchFile) | Where-Object { $_ -match '^\s*DLSS=' } | Select-Object -First 1
        if ($dlssLine) { $Dlss = ($dlssLine -split '=', 2)[1].Trim(); $playArgs[3] = $Dlss }
        Copy-Item -LiteralPath $switchFile -Destination (Join-Path $out 'switches.txt')
        Note "switches from runs\switches.txt: $Switches"
    }
    if ($KeysFile) {
        if (-not (Test-Path $KeysFile)) { Set-Content -LiteralPath $KeysFile -Value '' -NoNewline }
        $playArgs += @('--set', "VICTORY_KEYS_FILE=$KeysFile")
    }
    # (A comma splits only before another switch: a value may hold commas, e.g. VICTORY_PROFILE.)
    foreach ($sw in ($Switches -split ';|,(?=\s*VICTORY_)' | Where-Object { $_ -match '^\s*VICTORY_[A-Z0-9_]+=' })) {
        $playArgs += @('--set', $sw.Trim())
    }
    Note ("run: victory.exe {0} for {1} s" -f ($playArgs -join ' '), $RunSeconds)
    # stdin from an empty file: the launcher asks no questions when its input is not a terminal.
    $emptyIn = Join-Path $out 'stdin-empty.txt'
    Set-Content -LiteralPath $emptyIn -Value '' -NoNewline
    $p = Start-Process -FilePath $victory -ArgumentList $playArgs -WorkingDirectory $repo -PassThru `
        -RedirectStandardInput $emptyIn -RedirectStandardOutput (Join-Path $out 'play-stdout.txt') `
        -RedirectStandardError (Join-Path $out 'play-stderr.txt')

    # Sample system commit, the engine's processes and GPU memory every 2 s.
    $csv = Join-Path $out 'samples.csv'
    Set-Content -LiteralPath $csv -Value 'seconds,commit_gb,commit_limit_gb,available_gb,victory_private_gb,victory_ws_gb,gpu_dedicated_gb,gpu_shared_gb'
    Set-Content -LiteralPath (Join-Path $out 'memcensus.csv') -Value 'seconds,pid,private_lt1m_gb,private_1_16m_gb,private_16_256m_gb,private_ge256m_gb,private_writecombine_gb,mapped_gb,image_gb'
    $peakCommit = 0.0; $peakDedicated = 0.0; $peakShared = 0.0; $peakPrivate = 0.0
    $deadline = $runStart.AddSeconds($RunSeconds)
    while ((Get-Date) -lt $deadline) {
        $m = Get-CimInstance Win32_PerfFormattedData_PerfOS_Memory
        $procs = Get-Process -Name victory -ErrorAction SilentlyContinue
        if (-not $procs) { Note 'run: victory.exe exited before the deadline'; break }
        $private = ($procs | Measure-Object -Property PrivateMemorySize64 -Sum).Sum / 1GB
        $ws = ($procs | Measure-Object -Property WorkingSet64 -Sum).Sum / 1GB
        $gpuMem = Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory -ErrorAction SilentlyContinue |
            Where-Object { $pidMatch = $_.Name -match 'pid_(\d+)_'; $pidMatch -and ($procs.Id -contains [int]$Matches[1]) }
        $dedicated = ($gpuMem | Measure-Object -Property DedicatedUsage -Sum).Sum / 1GB
        $shared = ($gpuMem | Measure-Object -Property SharedUsage -Sum).Sum / 1GB
        $sec = ((Get-Date) - $runStart).TotalSeconds
        # Invariant culture: a Polish locale would write decimal commas into the CSV.
        Add-Content -LiteralPath $csv -Value ([string]::Format([Globalization.CultureInfo]::InvariantCulture,
            '{0:F0},{1:F2},{2:F2},{3:F2},{4:F2},{5:F2},{6:F2},{7:F2}', $sec,
            ($m.CommittedBytes / 1GB), ($m.CommitLimit / 1GB), ($m.AvailableBytes / 1GB), $private, $ws, $dedicated, $shared))
        if ([int]$sec % 10 -lt 2) {
            foreach ($proc in $procs) {
                $c = [SureMemCensus]::Census($proc.Id)
                Add-Content -LiteralPath (Join-Path $out 'memcensus.csv') -Value ([string]::Format([Globalization.CultureInfo]::InvariantCulture,
                    '{0:F0},{1},{2:F2},{3:F2},{4:F2},{5:F2},{6:F2},{7:F2},{8:F2}', $sec, $proc.Id,
                    $c[0] / 1GB, $c[1] / 1GB, $c[2] / 1GB, $c[3] / 1GB, $c[4] / 1GB, $c[5] / 1GB, $c[6] / 1GB))
            }
        }
        if ([int]$sec % 60 -lt 2 -and $sec -gt 30) {
            foreach ($proc in $procs) {
                Add-Content -LiteralPath (Join-Path $out 'memsizes.txt') -Value ("{0:F0} s, pid {1}: {2}" -f $sec, $proc.Id, [SureMemCensus]::Sizes($proc.Id, 12))
            }
        }
        $peakCommit = [Math]::Max($peakCommit, $m.CommittedBytes / 1GB)
        $peakPrivate = [Math]::Max($peakPrivate, $private)
        $peakDedicated = [Math]::Max($peakDedicated, $dedicated)
        $peakShared = [Math]::Max($peakShared, $shared)
        Start-Sleep -Seconds 2
    }
    Note ("run: peak system commit {0:N1} GB, engine private {1:N1} GB, GPU dedicated {2:N2} GB, GPU shared {3:N2} GB" -f
        $peakCommit, $peakPrivate, $peakDedicated, $peakShared)

    # Stop the launcher and the game process it started.
    if (-not $p.HasExited) { taskkill /PID $p.Id /T /F | Out-Null }
    Get-Process -Name victory -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Seconds 2

    # The engine's own logs from this run.
    if (Test-Path $logs) {
        Get-ChildItem $logs -File | Where-Object { $_.LastWriteTime -ge $runStart } |
            ForEach-Object { Copy-Item -LiteralPath $_.FullName -Destination $out }
    }
    $crashes = Join-Path $env:LOCALAPPDATA 'VIctory\data\7952987A\crashes.log'
    if (Test-Path $crashes) {
        if ((Get-Item $crashes).LastWriteTime -ge $runStart) { Copy-Item -LiteralPath $crashes -Destination $out; Note 'run: crashes.log updated' }
    }
    # Windows' own record of running out of commit during the run.
    $exhaust = Get-WinEvent -FilterHashtable @{ LogName = 'System'; ProviderName = 'Microsoft-Windows-Resource-Exhaustion-Detector'; StartTime = $runStart } -ErrorAction SilentlyContinue
    Note ("run: resource-exhaustion events {0}" -f @($exhaust).Count)
}

Note "done: $out"
Stop-Transcript | Out-Null
Write-Host ''
Write-Host "Report: $out" -ForegroundColor Green
