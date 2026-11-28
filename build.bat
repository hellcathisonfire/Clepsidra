@echo off
setlocal
title Building Clepsidra

where cargo >nul 2>nul
if errorlevel 1 (
  echo.
  echo  Rust is not installed yet.
  echo  Install it from https://rustup.rs ^(default options^), then run this file again.
  echo.
  start https://rustup.rs
  pause
  exit /b 1
)

echo.
echo  Building Clepsidra (release). The first build takes a few minutes...
echo.
cargo build --release
if errorlevel 1 (
  echo.
  echo  The build failed. If the error mentions "link.exe" or "cl.exe", install
  echo  Visual Studio Build Tools with "Desktop development with C++".
  pause
  exit /b 1
)

if not exist dist mkdir dist
copy /y target\release\clepsidra.exe dist\Clepsidra.exe >nul
echo.
echo  Done: dist\Clepsidra.exe
echo.
explorer dist
pause
