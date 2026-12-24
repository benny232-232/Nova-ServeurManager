@echo off
setlocal EnableExtensions
title NOVA Server Manager - Construction de l'installateur Windows

rem Construit desktop\release\NOVA-Server-Manager-Setup-*.exe (NSIS x64), sans droits administrateur,
rem avec le Node.js 20 portable installe par installer-nova.bat.
cd /d "%~dp0"

set "NODE_PORTABLE=%LOCALAPPDATA%\NOVA\node20\node-v20.20.2-win-x64"

if not exist "%~dp0desktop\package.json" (
  echo [erreur] Dossier desktop introuvable. Placez ce fichier a la racine du dossier nova.
  pause
  exit /b 1
)

rem Utiliser le Node.js 20 portable s'il est present, sinon le Node.js du PATH.
if exist "%NODE_PORTABLE%\npm.cmd" (
  set "PATH=%NODE_PORTABLE%;%PATH%"
) else (
  where npm >nul 2>nul
  if errorlevel 1 (
    echo.
    echo Node.js 20 portable n'est pas installe. Double-cliquez d'abord sur installer-nova.bat.
    echo.
    pause
    exit /b 1
  )
)

rem Verifier que la version de Node.js est 20 ou plus.
set "NODE_MAJOR="
for /f "tokens=1 delims=v." %%v in ('node -v 2^>nul') do set "NODE_MAJOR=%%v"
set /a NODE_MAJOR=NODE_MAJOR 2>nul
if %NODE_MAJOR% GEQ 20 goto :node_ready
echo.
echo Node.js 20 ou plus est requis. Version trouvee :
node -v
echo Double-cliquez sur installer-nova.bat puis relancez ce fichier.
echo.
pause
exit /b 1

:node_ready
echo Node.js utilise :
node -v

pushd "%~dp0desktop"

if not exist "node_modules\electron-builder\package.json" (
  echo Installation des dependances de construction, cela peut prendre quelques minutes...
  call npm install --no-audit --no-fund
  if errorlevel 1 (
    popd
    echo [erreur] npm install a echoue. Verifiez la connexion Internet puis relancez ce fichier.
    pause
    exit /b 1
  )
)

echo Construction de l'installateur Windows, cela peut prendre quelques minutes...
call npm run dist:win
if errorlevel 1 (
  popd
  echo [erreur] La construction a echoue. Lisez les messages ci-dessus.
  pause
  exit /b 1
)
popd

if not exist "%~dp0desktop\release\NOVA-Server-Manager-Setup-*.exe" (
  echo [erreur] Installateur introuvable dans desktop\release apres la construction.
  pause
  exit /b 1
)

echo.
echo Installateur cree :
dir /b "%~dp0desktop\release\NOVA-Server-Manager-Setup-*.exe"
echo Dossier : %~dp0desktop\release
echo.
pause
exit /b 0
