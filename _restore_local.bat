@echo off
REM 2ndBrain: Server-Datenbank aus einem Backup von _backup_local.bat wiederherstellen.
REM ERSETZT ALLE Server-Daten. Vorher wird automatisch ein Sicherheits-Backup erstellt.
REM Usage: _restore_local.bat data\backups\secondbrain-2026-11-29_030000.dump
REM        (or drag the .dump file onto this script)
setlocal
cd /d "%~dp0"
set COMPOSE=docker compose -f deploy\compose\docker-compose.yml
if "%~1"=="" (echo Aufruf: %~nx0 ^<backup.dump^> & pause & exit /b 2)
if not exist "%~1" (echo Nicht gefunden: %~1 & pause & exit /b 2)
%COMPOSE% exec -T postgres pg_restore --list < "%~1" > nul || (echo Kein gueltiges Backup: %~1 & pause & exit /b 1)

echo Das ERSETZT ALLE Server-Daten durch: %~1
set /p ANSWER=Zum Fortfahren RESTORE eingeben: 
if not "%ANSWER%"=="RESTORE" (echo Abgebrochen. & pause & exit /b 1)

echo Sicherheits-Backup des aktuellen Stands ...
set NO_PAUSE=1
call _backup_local.bat || goto :error
%COMPOSE% --profile tunnel stop server || goto :error
%COMPOSE% exec -T postgres pg_restore -U secondbrain -d secondbrain --clean --if-exists --no-owner --no-privileges --single-transaction < "%~1" || goto :error
%COMPOSE% --profile tunnel up -d || goto :error
echo Wiederhergestellt. Der Server startet wieder.
pause
exit /b 0

:error
echo.
echo FEHLER - siehe Ausgabe oben. Server wird wieder gestartet.
%COMPOSE% --profile tunnel up -d
pause
exit /b 1
