@echo off
setlocal
cd /d "%~dp0"
echo NAS Market v2.1.0 - V2 review only
python -c "import sys;assert sys.version_info >= (3,9)" >nul 2>&1
if errorlevel 1 goto launcher
python "NAS-review-v2.1.0.pyz" --apply
goto result
:launcher
py -3 "NAS-review-v2.1.0.pyz" --apply
:result
if errorlevel 1 goto failed
echo V2 review verified. V1 unchanged.
pause
exit /b 0
:failed
echo Deployment not verified. See the error above.
pause
exit /b 1
