@echo off
setlocal
cd /d "%~dp0"
start "" /wait "%~dp0dotstack.exe" --preview-selftest
set "RC=%ERRORLEVEL%"
echo Preview selftest exit code: %RC%
echo Return the automatically generated m2-preview-test-*.zip report.
pause
exit /b %RC%
