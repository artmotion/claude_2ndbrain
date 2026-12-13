@echo off
REM 2ndBrain (compose files in deploy\compose, Cloudflare tunnel profile): start with the images already built (first time: _build.bat).
REM Works from anywhere (double-click): changes to this folder first.
cd /d "%~dp0"

docker compose -f deploy\compose\docker-compose.yml --profile tunnel up -d || goto :error
docker compose -f deploy\compose\docker-compose.yml --profile tunnel ps
exit /b 0

:error
echo.
echo FEHLER - siehe Ausgabe oben.
pause
exit /b 1
