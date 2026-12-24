@echo off
rem One-click setup on Windows: double-click this file. The steps are in scripts\setup.ps1.
cd /d "%~dp0"
if not exist scripts\setup.ps1 (echo Unzip the whole folder first, then run setup.bat from there. & pause & exit /b 1)
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\setup.ps1 %*
set RC=%errorlevel%
pause
exit /b %RC%
