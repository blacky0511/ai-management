@echo off
setlocal
cd /d "%~dp0"
python server.py %*
set "RESULT=%ERRORLEVEL%"
if not "%RESULT%"=="0" echo Scout Office did not start. No ready URL was claimed.
exit /b %RESULT%
