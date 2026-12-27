@echo off
setlocal
python "%~dp0orbit.py" check
exit /b %errorlevel%
