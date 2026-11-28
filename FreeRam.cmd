@echo off
rem Closes common background apps (browser, Discord, launchers) to free RAM before a test run.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0tools\free-ram.ps1"
echo.
pause
