@echo off
setlocal
cd /d "%~dp0"
set "FF=E:\EnCoder\FFMpeg\git\bin"
if not exist "%FF%\ffmpeg.exe" set "FF=%~dp0"
if not exist "%FF%\ffmpeg.exe" goto missing
if not exist "%FF%\ffprobe.exe" goto missing
if "%~1"=="" (
  dotstack-m03.exe --ffmpeg "%FF%\ffmpeg.exe" --ffprobe "%FF%\ffprobe.exe"
) else (
  dotstack-m03.exe --ffmpeg "%FF%\ffmpeg.exe" --ffprobe "%FF%\ffprobe.exe" --real %*
)
set "RC=%ERRORLEVEL%"
echo Exit code: %RC%
pause
exit /b %RC%
:missing
echo FGS special FFmpeg and matching ffprobe required.
pause
exit /b 2
