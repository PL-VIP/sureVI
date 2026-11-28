# sureVI: checks that the repository is ready for its first commit to https://github.com/PL-VIP/sureVI.
# Nothing is committed or pushed. It does these, and writes ..\runs\github-<date>\report.txt:
#   - git init (only if there is no .git yet) and adds the remote "origin" if it is missing;
#   - checks that the game's folder, NVIDIA's and AMD's files, local settings and build output are ignored;
#   - lists what the first "git add ." would add, and looks for binaries, big files and paths of this PC in them;
#   - runs "cargo xtask policy", the asset-policy check that the pre-commit hook and CI run.
# Windows PowerShell 5.1 compatible. ASCII only.
param(
    [string]$Remote = 'https://github.com/PL-VIP/sureVI.git'
)
$ErrorActionPreference = 'Continue'
$repo = Split-Path $PSScriptRoot -Parent
$root = Split-Path $repo -Parent
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$out = Join-Path $root "runs\github-$stamp"
New-Item -ItemType Directory -Force -Path $out | Out-Null
$report = Join-Path $out 'report.txt'
$script:bad = 0
function Say([string]$line, [string]$color = 'Gray') { Write-Host $line -ForegroundColor $color; Add-Content -LiteralPath $report -Value $line }
function Pass([string]$line) { Say "ok:   $line" 'Green' }
function Warn([string]$line) { Say "warn: $line" 'Yellow' }
function Fail([string]$line) { $script:bad++; Say "FAIL: $line" 'Red' }

Say "sureVI GitHub check $stamp"
Say "repo: $repo"

$git = Get-Command git -ErrorAction SilentlyContinue
if (-not $git) {
    Fail 'git is not installed (https://git-scm.com/download/win), nothing else can be checked'
    Say "done: $out"
    exit 1
}
Say ("git: " + (& git --version))
Set-Location $repo

# 1. Repository and remote.
if (-not (Test-Path (Join-Path $repo '.git'))) {
    & git init -b main 2>&1 | ForEach-Object { Say "git init: $_" }
    if (-not (Test-Path (Join-Path $repo '.git'))) { Fail 'git init did not make a .git folder' }
} else {
    Pass '.git exists'
}
$remotes = (& git remote 2>$null)
if ($remotes -notcontains 'origin') {
    & git remote add origin $Remote 2>&1 | ForEach-Object { Say "git remote add: $_" }
}
Say ("origin: " + ((& git remote get-url origin 2>$null) -join ' '))
if (-not (& git config user.name) -or -not (& git config user.email)) {
    Warn 'git user.name / user.email are not set: the first commit will ask for them (git config --global user.name "..." and user.email)'
}

# 2. What must be ignored.
$mustIgnore = @(
    'nvidia-sdk/Streamline/bin/x64/nvngx_dlss.dll',
    'nvidia-sdk/Streamline/bin/x64/sl.dlss.dll',
    'nvidia-sdk/Streamline/license.txt',
    'amd-sdk/anything.dll',
    'victory.toml',
    'victory-settings.txt',
    'target/release/victory.exe',
    'GtaFIies/GTA6.Xbox.v1.0.2.1/game_scarlett_master.exe',
    'runs/anything/summary.txt',
    'game_scarlett_master.exe',
    'something.rpf'
)
foreach ($p in $mustIgnore) {
    & git check-ignore -q -- $p
    if ($LASTEXITCODE -eq 0) { Pass "ignored: $p" } else { Fail "NOT ignored: $p" }
}

# 3. What "git add ." would add.
$files = @(& git -c core.quotepath=off ls-files --others --exclude-standard --cached | Sort-Object -Unique)
Say "files to commit: $($files.Count)"
$total = 0
$binaryExt = '\.(exe|dll|pdb|lib|obj|exp|zip|7z|rar|cab|msi|dds|ktx2?|wav|ogg|opus|mp3|mp4|bik|bk2|rpf|pak|bin|dxil|dxbc|cso|spv|xvd|xvc|msixvc)$'
$textExt = '\.(rs|md|toml|txt|yml|yaml|json|ps1|cmd|sh|py|hlsl|hlsli)$'
$privacy = @()
foreach ($f in $files) {
    $full = Join-Path $repo $f
    if (-not (Test-Path -LiteralPath $full)) { continue }
    $len = (Get-Item -LiteralPath $full).Length
    $total += $len
    if ($f -match $binaryExt -and $f -ne 'crates/victory-formats/src/bcpack-tables.bin') { Fail "binary-looking file would be committed: $f" }
    if ($len -gt 640KB) { Fail "file over 640 KiB: $f ($len bytes)" }
    if ($f -match '^(nvidia-sdk|amd-sdk|target|runs)/') { Fail "would be committed but must not be: $f" }
    if ($f -match $textExt) {
        $hits = Select-String -LiteralPath $full -Pattern 'C:\\Users\\', ([regex]::Escape($env:USERNAME)) -SimpleMatch:$false -ErrorAction SilentlyContinue | Select-Object -First 3
        foreach ($h in $hits) { $privacy += "${f}:$($h.LineNumber): $($h.Line.Trim())" }
    }
}
Say ("total size: {0:N1} MiB" -f ($total / 1MB))
if ($privacy.Count -gt 0) {
    Warn "paths or the user name of this PC appear in these files (check that they are meant to be public):"
    $privacy | Select-Object -First 30 | ForEach-Object { Say "      $_" 'Yellow' }
} else {
    Pass 'no path or user name of this PC in any text file'
}
Say 'top-level entries that would be committed:'
$files | ForEach-Object { ($_ -split '/')[0] } | Group-Object | Sort-Object Name | ForEach-Object { Say ("      {0} ({1} files)" -f $_.Name, $_.Count) }

# 4. The asset policy (needs cargo).
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if (-not (Get-Command cargo -ErrorAction SilentlyContinue) -and (Test-Path $cargoBin)) { $env:Path = "$cargoBin;$env:Path" }
if (Get-Command cargo -ErrorAction SilentlyContinue) {
    $policy = & cargo xtask policy 2>&1
    $code = $LASTEXITCODE
    $policy | Select-Object -Last 15 | ForEach-Object { Say "policy: $_" }
    if ($code -eq 0) { Pass 'cargo xtask policy' } else { Fail 'cargo xtask policy found problems' }
} else {
    Warn 'cargo not found: cargo xtask policy was not run (the pre-commit hook and CI run it)'
}

Say ''
if ($script:bad -eq 0) {
    Say 'READY. The first commit, from this folder:' 'Green'
    Say '  git add .'
    Say '  git commit -m "Initial commit: sureVI"'
    Say '  git branch -M main'
    Say '  git push -u origin main'
    Say '  cargo xtask install-hooks      (optional: runs the asset policy on every later commit)'
} else {
    Say "NOT READY: $script:bad problem(s) above." 'Red'
}
Say "report: $report"
