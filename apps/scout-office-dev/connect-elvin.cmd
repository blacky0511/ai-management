@echo off
setlocal
py -3.12 -B -X utf8 "%~dp0office_telegram.py" --connect
if errorlevel 1 pause
