@echo off
setlocal EnableExtensions
title NOVA Server Manager - Installation

rem Tout-en-un, sans droits administrateur :
rem prepare Node.js 20 (version portable fournie avec NOVA, ou telechargee dans
rem le profil utilisateur si besoin), puis lance NOVA avec lancer-nova.bat.
cd /d "%~dp0"

set "NODE_ZIP_NAME=node-v20.20.2-win-x64.zip"
set "NODE_ZIP_SHA256=dc3700fdd57a63eedb8fd7e3c7baaa32e6a740a1b904167ff4204bc68ed8bf77"
set "NODE_ZIP_URL=https://nodejs.org/dist/v20.20.2/node-v20.20.2-win-x64.zip"
set "NODE_HOME=%LOCALAPPDATA%\NOVA\node20"
set "NODE_PORTABLE=%NODE_HOME%\node-v20.20.2-win-x64"
set "NODE_PROGRAM=%ProgramFiles%\nodejs"
rem Node.js 20 fourni avec NOVA, extrait dans .tools\node20 (ignore par git).
set "NODE_LOCAL=%~dp0.tools\node20\node-v20.20.2-win-x64"

rem ------------------------------------------------------------ Node.js 20
rem Rien a faire si Node.js 20 ou plus est deja disponible.
call :node_ok
if not errorlevel 1 goto :after_node

echo Node.js 20 est requis.
echo Aucun droit administrateur n'est necessaire.

set "ZIP=%~dp0node20\%NODE_ZIP_NAME%"
if exist "%ZIP%" goto :check_zip

if not exist "%NODE_HOME%" mkdir "%NODE_HOME%"
set "ZIP=%NODE_HOME%\%NODE_ZIP_NAME%"
echo Telechargement de Node.js 20 depuis nodejs.org...
where curl.exe >nul 2>nul
if errorlevel 1 goto :download_ps
curl.exe -fL --retry 3 -o "%ZIP%" "%NODE_ZIP_URL%"
if not errorlevel 1 goto :check_zip
:download_ps
powershell -NoProfile -Command "[Net.ServicePointManager]::SecurityProtocol = 3072; Invoke-WebRequest -Uri $env:NODE_ZIP_URL -OutFile $env:ZIP -UseBasicParsing"
if errorlevel 1 goto :fail

:check_zip
set "HASH="
for /f "skip=1 delims=" %%h in ('certutil -hashfile "%ZIP%" SHA256 2^>nul') do if not defined HASH set "HASH=%%h"
set "HASH=%HASH: =%"
if /i not "%HASH%"=="%NODE_ZIP_SHA256%" (
  echo [erreur] Archive de Node.js invalide : empreinte SHA-256 incorrecte.
  goto :fail
)

if not exist "%NODE_HOME%" mkdir "%NODE_HOME%"
echo Decompression de Node.js 20 dans %NODE_PORTABLE%...
powershell -NoProfile -Command "Expand-Archive -LiteralPath $env:ZIP -DestinationPath $env:NODE_HOME -Force"
if errorlevel 1 goto :fail
if not exist "%NODE_PORTABLE%\node.exe" (
  echo [erreur] Node.js reste introuvable apres la decompression.
  goto :fail
)
rem Supprimer l'archive telechargee dans le profil (pas celle fournie avec NOVA).
if exist "%NODE_HOME%\%NODE_ZIP_NAME%" del /q "%NODE_HOME%\%NODE_ZIP_NAME%"

set "PATH=%NODE_PORTABLE%;%PATH%"
call :node_ok
if errorlevel 1 goto :fail
goto :after_node

:fail
echo.
echo [erreur] Preparation de Node.js 20 impossible.
echo Verifiez que le fichier node20\%NODE_ZIP_NAME% est present et intact,
echo ou la connexion Internet, puis relancez ce fichier.
echo Vous pouvez aussi telecharger Node.js 20 manuellement depuis https://nodejs.org/
pause
exit /b 1

:after_node
echo Node.js :
node -v
call "%~dp0lancer-nova.bat"
exit /b %ERRORLEVEL%

rem ------------------------------------------------------------ Sous-programmes
rem Reussit (errorlevel 0) si une commande node 20 ou plus est disponible dans le PATH,
rem dans C:\Program Files\nodejs, dans .tools\node20 (archive fournie, verifiee)
rem ou dans la copie portable du profil utilisateur.
:node_ok
call :path_node_ok
if not errorlevel 1 exit /b 0
if exist "%NODE_PROGRAM%\node.exe" (
  set "PATH=%NODE_PROGRAM%;%PATH%"
  call :path_node_ok
  if not errorlevel 1 exit /b 0
)
call :node_local_ok
if not errorlevel 1 exit /b 0
if exist "%NODE_PORTABLE%\node.exe" (
  set "PATH=%NODE_PORTABLE%;%PATH%"
  call :path_node_ok
  if not errorlevel 1 exit /b 0
)
exit /b 1

rem Extrait node20\node-v20.20.2-win-x64.zip dans .tools\node20 apres verification
rem SHA-256 (script scripts\windows\preparer-node20.ps1). Le PATH n'est modifie
rem que pour cette session.
:node_local_ok
if exist "%NODE_LOCAL%\node.exe" (
  set "PATH=%NODE_LOCAL%;%PATH%"
  call :path_node_ok
  if not errorlevel 1 exit /b 0
)
if not exist "%~dp0node20\%NODE_ZIP_NAME%" exit /b 1
if not exist "%~dp0scripts\windows\preparer-node20.ps1" exit /b 1
echo Preparation de Node.js 20 fourni avec NOVA (verification SHA-256)...
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\windows\preparer-node20.ps1" -RacineNova "%~dp0."
if errorlevel 1 exit /b 1
if not exist "%NODE_LOCAL%\node.exe" exit /b 1
set "PATH=%NODE_LOCAL%;%PATH%"
call :path_node_ok
if not errorlevel 1 exit /b 0
exit /b 1

:path_node_ok
set "NODE_MAJOR="
where node >nul 2>nul
if errorlevel 1 exit /b 1
for /f "tokens=1 delims=v." %%v in ('node -v 2^>nul') do set "NODE_MAJOR=%%v"
if not defined NODE_MAJOR exit /b 1
set /a NODE_MAJOR=NODE_MAJOR 2>nul
if %NODE_MAJOR% GEQ 20 exit /b 0
exit /b 1
