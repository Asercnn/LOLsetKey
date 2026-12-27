@echo off
cd /d "%~dp0"
set "VC=%LOCALAPPDATA%\LOLDev\Contents\VC\Tools\MSVC\14.44.35207"
set "SDK=%LOCALAPPDATA%\LOLDev\SDK\Windows Kits\10"
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
if exist "%VC%\bin\Hostx64\x64\link.exe" (
  set "PATH=%VC%\bin\Hostx64\x64;%SDK%\bin\10.0.26100.0\x64;%PATH%"
  set "LIB=%VC%\lib\x64;%SDK%\Lib\10.0.26100.0\ucrt\x64;%SDK%\Lib\10.0.26100.0\um\x64;%LIB%"
  set "INCLUDE=%VC%\include;%SDK%\Include\10.0.26100.0\ucrt;%SDK%\Include\10.0.26100.0\shared;%SDK%\Include\10.0.26100.0\um;%INCLUDE%"
)
