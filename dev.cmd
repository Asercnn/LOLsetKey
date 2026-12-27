@echo off
setlocal
call "%~dp0env.cmd"
call pnpm.cmd tauri dev
if errorlevel 1 (
  pause
  exit /b 1
)
