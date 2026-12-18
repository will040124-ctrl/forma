@echo off
setlocal DisableDelayedExpansion
start "" "%~dp0..\forma-hifi.exe" --preview-lyrics "%~dp0Express.flac" --preview-style nebbia
