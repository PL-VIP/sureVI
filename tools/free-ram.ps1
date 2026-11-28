# Closes common background apps before a test run, to leave as much commit and RAM as possible for the game.
# Only the apps named below are touched; the build, the baseline script, terminals and Claude are left alone.
# Each app is asked to close first, then stopped if it is still running 5 s later (tray apps such as Discord
# only hide their window when asked).
$apps = @('brave', 'discord', 'ChatGPT', 'steam', 'steamwebhelper', 'EpicGamesLauncher', 'EpicWebHelper', 'Medal',
    'MedalEncoder', 'HD-Player', 'BlueStacksServices', 'RobloxPlayerBeta', 'RobloxStudioBeta', 'PrismLauncher',
    'OneDrive', 'NVIDIA Overlay')

function CommitGb { (Get-CimInstance Win32_PerfFormattedData_PerfOS_Memory).CommittedBytes / 1GB }
$before = CommitGb

$found = Get-Process -Name $apps -ErrorAction SilentlyContinue
if (-not $found) {
    Write-Host 'None of the listed apps are running.'
} else {
    $found | Group-Object Name | ForEach-Object {
        $mb = ($_.Group | Measure-Object -Property PrivateMemorySize64 -Sum).Sum / 1MB
        Write-Host ('closing {0} ({1} processes, {2:N0} MB)' -f $_.Name, $_.Count, $mb)
    }
    $found | ForEach-Object { $null = $_.CloseMainWindow() }
    Start-Sleep -Seconds 5
    Get-Process -Name $apps -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Seconds 2
}

$after = CommitGb
Write-Host ''
Write-Host ('commit: {0:N1} GB before, {1:N1} GB after' -f $before, $after) -ForegroundColor Green
Write-Host 'Biggest processes still running:'
Get-Process | Sort-Object PrivateMemorySize64 -Descending | Select-Object -First 12 |
    Format-Table Name, Id, @{ n = 'Private MB'; e = { [int]($_.PrivateMemorySize64 / 1MB) } } -AutoSize
