@echo off
setlocal
call "%~dp0env.cmd"
call pnpm.cmd tauri build --no-bundle
if errorlevel 1 (
  pause
  exit /b 1
)
