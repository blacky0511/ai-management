@echo off
setlocal
cd /d "%~dp0"
python verify.py
exit /b %ERRORLEVEL%
