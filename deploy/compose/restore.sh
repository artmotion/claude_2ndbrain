#!/usr/bin/env bash
# 2ndBrain server restore: replace the database with a dump from ./backup.sh.
#
#   ./restore.sh ../../data/backups/secondbrain-2026-11-29_030000.dump
#
# This REPLACES everything the server holds (accounts, vaults, notes, history)
# with the dump's content. Before it does, it takes a safety backup of the
# current state with ./backup.sh, so a restore can itself be undone.
# The server is stopped during the restore and started again afterwards; the
# migrate job runs first, so a dump from an older version is brought up to
# date. Desktop apps reconnect on their own.
set -euo pipefail
cd "$(dirname "$0")"

file="${1:-}"
if [[ -z "$file" || ! -f "$file" ]]; then
  echo "Usage: $0 <backup.dump>" >&2
  exit 2
fi
if [[ -f "$file.sha256" ]]; then
  ( cd "$(dirname "$file")" && sha256sum -c "$(basename "$file").sha256" )
fi
docker compose exec -T postgres pg_restore --list < "$file" > /dev/null

echo "This replaces ALL server data with: $file"
read -r -p "Type RESTORE to continue: " answer
[[ "$answer" == "RESTORE" ]] || { echo "Cancelled."; exit 1; }

echo "Safety backup of the current state first …"
./backup.sh

docker compose stop server
echo "Restoring …"
docker compose exec -T postgres \
  pg_restore -U secondbrain -d secondbrain --clean --if-exists --no-owner --no-privileges \
  --single-transaction < "$file"
docker compose up -d
echo "Restored. The server is starting again: docker compose ps"
