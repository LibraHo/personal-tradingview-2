@echo off
pwsh.exe -NoProfile -File "%~dp0open_review.ps1" -Setup -OpenBrowser
if errorlevel 1 pause
