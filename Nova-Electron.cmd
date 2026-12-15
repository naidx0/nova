@echo off
rem Nova-Electron.cmd: a debug engine and the dev Electron app.
rem Nova-Electron.cmd release <dir>: release engine and daemon, packaged into <dir> (a fresh folder), then started.
setlocal
cd /d "%~dp0"
if /i "%~1"=="release" goto release
rem The debug host launches the checkout build.
set "CARGO_TARGET_DIR=%~dp0target"
cargo build --locked -p seq-bridge -p sequence-daemon || exit /b 1
cd desktop
if not exist node_modules\.bin\vite.cmd (
  call npm ci || exit /b 1
)
call npm run build || exit /b 1
call npm start
exit /b

:release
if "%~2"=="" (
  echo Usage: Nova-Electron.cmd release ^<fresh staging folder^>
  exit /b 1
)
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%~dp0target"
for %%I in ("%CARGO_TARGET_DIR%") do set "CARGO_TARGET_DIR=%%~fI"
cargo build --release --locked -p seq-bridge -p sequence-daemon || exit /b 1
cd desktop
if not exist node_modules\.bin\vite.cmd (
  call npm ci || exit /b 1
)
call npm run package -- "%~f2" "%CARGO_TARGET_DIR%\release\seq-bridge.exe" "%CARGO_TARGET_DIR%\release\seqd.exe" || exit /b 1
start "" "%~f2\sequence.exe"
