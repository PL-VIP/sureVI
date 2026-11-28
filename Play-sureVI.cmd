@echo off
rem Starts the game with the sureVI settings for the reference laptop: Series S profile, DLSS Performance.
rem   Play-sureVI.cmd                      uses ..\GtaFIies\GTA6.Xbox.v1.0.2.1
rem   Play-sureVI.cmd "D:\MyDump"         another folder with game_scarlett_master.exe in it
rem Builds victory.exe the first time (a few minutes). F1 in the game opens the settings menu.
rem The game files are yours and stay outside this repository.
setlocal
cd /d "%~dp0"
set "GAME=%~1"
if "%GAME%"=="" set "GAME=%~dp0..\GtaFIies\GTA6.Xbox.v1.0.2.1"
if not exist "%GAME%\game_scarlett_master.exe" (
  echo Not found: %GAME%\game_scarlett_master.exe
  echo Give the folder of your own dump as the first argument, or see README.md ^(Folder layout^).
  pause
  exit /b 2
)
if not exist "target\release\victory.exe" (
  echo Building victory.exe ^(several minutes the first time^)...
  cargo build --release --locked -p victory
  if errorlevel 1 (
    echo The build failed. See README.md ^(Requirements^).
    pause
    exit /b 1
  )
)
"target\release\victory.exe" play "%GAME%\game_scarlett_master.exe" --series-s --dlss performance --fps 1000 --no-framegen-ready
echo.
pause
