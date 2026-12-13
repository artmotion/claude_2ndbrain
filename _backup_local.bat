@echo off
REM 2ndBrain: Backup der Server-Datenbank (pg_dump) in data\backups\ (oder BACKUP_DIR).
REM Enthaelt Konten, Rechte, Notizen samt Verlauf und - beim Standard-Blob-Store - die Anhaenge.
REM Der Server laeuft dabei weiter. Wiederherstellen: _restore_local.bat <datei.dump>
REM Works from anywhere (double-click): changes to this folder first.
setlocal
cd /d "%~dp0"
set COMPOSE=docker compose -f deploy\compose\docker-compose.yml
if "%BACKUP_DIR%"=="" set BACKUP_DIR=data\backups
if not exist "%BACKUP_DIR%" mkdir "%BACKUP_DIR%"
for /f %%i in ('powershell -NoProfile -Command "Get-Date -Format yyyy-MM-dd_HHmmss"') do set STAMP=%%i
set FILE=%BACKUP_DIR%\secondbrain-%STAMP%.dump

echo Sichere die Datenbank nach %FILE% ...
%COMPOSE% exec -T postgres pg_dump -U secondbrain -d secondbrain --format=custom --no-owner --no-privileges > "%FILE%.partial" || goto :error
REM A dump pg_restore cannot list is not a backup.
%COMPOSE% exec -T postgres pg_restore --list < "%FILE%.partial" > nul || goto :error
move /y "%FILE%.partial" "%FILE%" > nul || goto :error
echo OK: %FILE%
if "%NO_PAUSE%"=="" pause
exit /b 0

:error
del /q "%FILE%.partial" 2> nul
echo.
echo FEHLER - Backup fehlgeschlagen, siehe Ausgabe oben.
if "%NO_PAUSE%"=="" pause
exit /b 1
