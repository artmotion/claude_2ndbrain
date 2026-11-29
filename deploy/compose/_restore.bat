@echo off
rem 2ndBrain server restore on Windows. REPLACES all server data with the dump.
rem Usage: _restore.bat ..\..\data\backups\secondbrain-2026-11-29_030000.dump
setlocal
cd /d "%~dp0"
if "%~1"=="" (echo Usage: %~nx0 ^<backup.dump^> & exit /b 2)
if not exist "%~1" (echo Not found: %~1 & exit /b 2)
docker compose exec -T postgres pg_restore --list < "%~1" > nul || (echo Not a valid dump. & exit /b 1)
echo This replaces ALL server data with: %~1
set /p ANSWER=Type RESTORE to continue: 
if not "%ANSWER%"=="RESTORE" (echo Cancelled. & exit /b 1)
echo Safety backup of the current state first ...
call _backup.bat || exit /b 1
docker compose stop server
docker compose exec -T postgres pg_restore -U secondbrain -d secondbrain --clean --if-exists --no-owner --no-privileges --single-transaction < "%~1" || (echo Restore FAILED. & docker compose up -d & exit /b 1)
docker compose up -d
echo Restored. The server is starting again.
