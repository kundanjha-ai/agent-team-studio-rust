@echo off
rem Starts Agent Team Studio from wherever this folder is. Add --browser to use your web browser instead.
cd /d "%~dp0"
set "PATH=%PATH%;%LOCALAPPDATA%\Microsoft\WinGet\Links;%USERPROFILE%\.local\bin;%USERPROFILE%\.cargo\bin"
set APP=target\release\agent-team-studio.exe
if not exist %APP% (echo The program is not built yet. Run setup.bat first. & pause & exit /b 1)
start "" %APP% %*
