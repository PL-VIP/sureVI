@echo off
rem sureVI baseline: environment report, build, shader translation and a short timed run.
rem Options are passed to tools\baseline.ps1, e.g.  Baseline.cmd -RunSeconds 600 -SkipBuild
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0tools\baseline.ps1" %*
echo.
pause
