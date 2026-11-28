@echo off
rem A run driven without a person at the keyboard: rebuilds if the code changed, 15 minutes, Series S. The engine reads keys
rem appended to ..\runs\keys.txt (VICTORY_KEYS_FILE) while it runs; whoever drives the test writes them.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0tools\baseline.ps1" -SkipShaders -RunSeconds 900 -Label driven -KeysFile "%~dp0..\runs\keys.txt" %*
echo.
pause
