@echo off
setlocal
python "%~dp0orbit.py" start
exit /b %errorlevel%
