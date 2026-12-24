@echo off
setlocal EnableExtensions
title NOVA Server Manager - Lancement

rem Se placer dans le dossier de ce fichier (racine du dossier nova).
cd /d "%~dp0"

rem Node.js installe classiquement, version portable du profil utilisateur,
rem ou Node.js 20 fourni avec NOVA (extrait dans .tools\node20, hors git).
set "NODE_PROGRAM=%ProgramFiles%\nodejs"
set "NODE_PORTABLE=%LOCALAPPDATA%\NOVA\node20\node-v20.20.2-win-x64"
set "NODE_LOCAL=%~dp0.tools\node20\node-v20.20.2-win-x64"

rem 1) Version non installee generee par npm run pack ou npm run dist:win (dossier courant).
set "PACKED=%~dp0desktop\release\win-unpacked\NOVA Server Manager.exe"
if exist "%PACKED%" goto :start_packed

rem 2) Lancement depuis les sources du dossier courant : c'est toujours cette version
rem    qui est lancee, pour utiliser le code present dans ce dossier.
if exist "%~dp0desktop\package.json" goto :prepare_sources

rem 3) Aucune source locale : application Windows installee par l'installateur.
set "APP=%LOCALAPPDATA%\Programs\NOVA Server Manager\NOVA Server Manager.exe"
if exist "%APP%" goto :start_app

echo [erreur] Dossier desktop introuvable. Placez ce fichier a la racine du dossier nova.
pause
exit /b 1

:prepare_sources
rem Dependances deja installees (Electron + module SSH) : lancement direct.
if exist "%~dp0desktop\node_modules\electron\dist\electron.exe" if exist "%~dp0desktop\node_modules\ssh2\package.json" goto :start_sources

rem Node.js n'est necessaire que pour installer les dependances (premier lancement).
where npm >nul 2>nul
if not errorlevel 1 goto :npm_ready
if exist "%NODE_PROGRAM%\npm.cmd" set "PATH=%NODE_PROGRAM%;%PATH%"
where npm >nul 2>nul
if not errorlevel 1 goto :npm_ready
call :node_local_ok
if not errorlevel 1 goto :npm_ready
if exist "%NODE_PORTABLE%\npm.cmd" set "PATH=%NODE_PORTABLE%;%PATH%"
where npm >nul 2>nul
if not errorlevel 1 goto :npm_ready

echo.
echo Node.js n'est pas disponible. Double-cliquez d'abord sur installer-nova.bat.
echo.
pause
exit /b 1

rem Extrait node20\node-v20.20.2-win-x64.zip dans .tools\node20 apres verification
rem SHA-256 (script scripts\windows\preparer-node20.ps1). Le PATH n'est modifie
rem que pour cette session : rien n'est installe sur la machine.
:node_local_ok
if exist "%NODE_LOCAL%\npm.cmd" goto :node_local_path
if not exist "%~dp0node20\node-v20.20.2-win-x64.zip" exit /b 1
if not exist "%~dp0scripts\windows\preparer-node20.ps1" exit /b 1
echo Preparation de Node.js 20 fourni avec NOVA (verification SHA-256)...
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\windows\preparer-node20.ps1" -RacineNova "%~dp0."
if errorlevel 1 exit /b 1
if not exist "%NODE_LOCAL%\npm.cmd" exit /b 1
:node_local_path
set "PATH=%NODE_LOCAL%;%PATH%"
where npm >nul 2>nul
if errorlevel 1 exit /b 1
exit /b 0

:npm_ready
pushd "%~dp0desktop"
echo Premiere utilisation : installation des dependances de l'application Windows...
echo Cela peut prendre quelques minutes.
call npm install --no-audit --no-fund
if errorlevel 1 (
  popd
  echo [erreur] npm install a echoue. Verifiez la connexion Internet puis relancez ce fichier.
  pause
  exit /b 1
)
popd

if not exist "%~dp0desktop\node_modules\electron\dist\electron.exe" (
  echo [erreur] Electron est introuvable apres l'installation.
  pause
  exit /b 1
)
if not exist "%~dp0desktop\node_modules\ssh2\package.json" (
  echo [erreur] Le module SSH (ssh2) est introuvable apres l'installation.
  pause
  exit /b 1
)

:start_sources
echo Lancement de NOVA Server Manager...
start "" /D "%~dp0desktop" "%~dp0desktop\node_modules\electron\dist\electron.exe" .
exit /b 0

:start_app
echo Lancement de NOVA Server Manager...
start "" "%APP%"
exit /b 0

:start_packed
echo Lancement de NOVA Server Manager...
start "" "%PACKED%"
exit /b 0
