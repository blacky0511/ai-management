@echo off
setlocal
py -3.12 -B -X utf8 "%~dp0fold_board.py"
if errorlevel 1 pause
