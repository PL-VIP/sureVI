@echo off
rem A test run after a code change: rebuild (about a minute), keep the translated shaders, then play
rem 10 minutes in the Series S profile. Play into the first scene; the script closes the game at the end
rem and writes ..\runs\run-<date>-<time>-<label>\. Options go to tools\baseline.ps1, e.g.
rem   RunTest.cmd -RunSeconds 300 -Switches "VICTORY_CARD_BUFFERS_MB=512"
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0tools\baseline.ps1" -SkipShaders -RunSeconds 600 -Label test -TestFilter sure_vi %*
echo.
pause
