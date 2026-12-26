@echo off
setlocal
pushd "%~dp0"
if not defined VCToolsInstallDir for /f "usebackq tokens=*" %%a in (`"%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do call "%%a\VC\Auxiliary\Build\vcvars64.bat" >nul
if not defined VCToolsInstallDir exit /b 1
if not exist .build mkdir .build
if "%1"=="wall" goto wall
if "%1"=="cpp" goto app
if "%1"=="post" goto post
if "%1"=="district" goto district
if "%1"=="mesh" goto district
fxc /nologo /O3 /T vs_5_0 /E vertex /Fh .build\vertex.h /Vn vsBytes scene.hlsl || exit /b 1
for %%s in (cached reference mirrorCached mirrorReference light) do (
  fxc /nologo /O3 /T ps_5_0 /E %%s /Fh .build\%%s.h /Vn %%sBytes scene.hlsl || exit /b 1
)
:district
for %%s in (buildingVS shadowVS) do (
  fxc /nologo /O3 /T vs_5_0 /E %%s /Fh .build\%%s.h /Vn %%sBytes district.hlsl || exit /b 1
)
for %%s in (highSky facades) do (
  fxc /nologo /O3 /T ps_5_0 /E %%s /Fh .build\%%s.h /Vn %%sBytes district.hlsl || exit /b 1
)
if "%1"=="mesh" goto app
:post
fxc /nologo /O3 /T ps_5_0 /E joinViews /Fh .build\joinViews.h /Vn joinBytes doom.hlsl || exit /b 1
fxc /nologo /O3 /T ps_5_0 /E background /Fh .build\background.h /Vn backgroundBytes doom.hlsl || exit /b 1
fxc /nologo /O3 /T ps_5_0 /E resolve /Fh .build\resolve.h /Vn resolveBytes doom.hlsl || exit /b 1
:wall
for %%s in (stonePS reliefPS) do (
  fxc /nologo /O3 /T ps_5_0 /E %%s /Fh .build\%%s.h /Vn %%sBytes wall.hlsl || exit /b 1
)
if "%1"=="shader" exit /b 0
:app
cl /nologo /std:c++20 /O2 /MT /EHsc /utf-8 /Fo.build\player.obj player.cpp /Fe:FormaScene.exe
exit /b %errorlevel%
