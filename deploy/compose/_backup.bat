@echo off
rem 2ndBrain server backup on Windows (Docker Desktop). See backup.sh for details.
rem Writes ..\..\data\backups\secondbrain-<date>.dump ; set BACKUP_DIR to change it.
setlocal
cd /d "%~dp0"
if "%BACKUP_DIR%"=="" set BACKUP_DIR=..\..\data\backups
if not exist "%BACKUP_DIR%" mkdir "%BACKUP_DIR%"
for /f %%i in ('powershell -NoProfile -Command "Get-Date -Format yyyy-MM-dd_HHmmss"') do set STAMP=%%i
set FILE=%BACKUP_DIR%\secondbrain-%STAMP%.dump
echo Dumping the database to %FILE% ...
docker compose exec -T postgres pg_dump -U secondbrain -d secondbrain --format=custom --no-owner --no-privileges > "%FILE%.partial" || goto :fail
docker compose exec -T postgres pg_restore --list < "%FILE%.partial" > nul || goto :fail
move /y "%FILE%.partial" "%FILE%" > nul
echo OK: %FILE%
exit /b 0
:fail
del /q "%FILE%.partial" 2> nul
echo Backup FAILED.
exit /b 1
