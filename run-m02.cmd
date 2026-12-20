@echo off
setlocal
cd /d "%~dp0"
set "FF=E:\EnCoder\FFMpeg\x64\bin"
if not exist "%FF%\ffmpeg.exe" set "FF=%~dp0"
if not exist "%FF%\ffmpeg.exe" (
  echo FFmpeg not found next to the test tool or in the configured directory.
  echo Run dotstack-m02-interop-v4.exe --ffmpeg PATH --ffprobe PATH
  pause
  exit /b 2
)
dotstack-m02-interop-v4.exe --ffmpeg "%FF%\ffmpeg.exe" --ffprobe "%FF%\ffprobe.exe" --ten-only
set "RC=%ERRORLEVEL%"
echo Exit code: %RC%
pause
exit /b %RC%
