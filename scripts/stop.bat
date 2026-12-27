@echo off
setlocal
python "%~dp0orbit.py" stop
exit /b %errorlevel%
