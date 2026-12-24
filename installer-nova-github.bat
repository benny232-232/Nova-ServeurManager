@echo off
setlocal EnableExtensions
title NOVA Server Manager - Installation depuis GitHub

rem Telecharge la derniere release GitHub et lance l'installateur Windows.
rem Depot prive : definissez GITHUB_TOKEN avant de lancer ce fichier.
rem Options : installer-nova-github.bat -Check
rem            installer-nova-github.bat -Ref v1.1.0

cd /d "%~dp0"
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\windows\installer-github.ps1" %*
if errorlevel 1 (
  echo.
  echo [erreur] Installation interrompue. Lisez le message ci-dessus.
  pause
  exit /b 1
)
pause
exit /b 0
