@echo off
rem Checks that the repository is ready for its first commit to GitHub (nothing is committed or pushed).
rem Needs git. Report: ..\runs\github-<date>\report.txt
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0tools\prepare-github.ps1" %*
echo.
pause
