@echo off
setlocal
python "%~dp0orbit.py" setup
exit /b %errorlevel%
