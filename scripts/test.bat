@echo off
setlocal
python "%~dp0orbit.py" test
exit /b %errorlevel%
