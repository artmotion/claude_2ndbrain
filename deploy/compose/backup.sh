#!/usr/bin/env bash
# 2ndBrain server backup: one consistent pg_dump of the whole database.
#
#   ./backup.sh                 # → ../../data/backups/secondbrain-<date>.dump
#   BACKUP_DIR=/mnt/nas ./backup.sh
#   BACKUP_KEEP=30 ./backup.sh  # keep the newest 30 dumps (default 14)
#
# What is in it: accounts, vaults, members, permissions, every note's CRDT
# history and versions, the Trash, and — with the default BLOB_STORAGE=postgres
# — every attachment's bytes. With BLOB_STORAGE=s3 the bytes live in the bucket:
# back that up with the provider's own tools (versioning / replication).
#
# pg_dump takes a consistent snapshot while the server keeps running; nothing
# has to stop. The dump is written as *.partial, checked with pg_restore --list
# and only then renamed, so a half-written file never looks like a backup.
# Restore with ./restore.sh <file>.
set -euo pipefail
cd "$(dirname "$0")"

OUT_DIR="${BACKUP_DIR:-../../data/backups}"
KEEP="${BACKUP_KEEP:-14}"
mkdir -p "$OUT_DIR"

stamp="$(date +%Y-%m-%d_%H%M%S)"
file="$OUT_DIR/secondbrain-$stamp.dump"

echo "Dumping the database to $file …"
docker compose exec -T postgres \
  pg_dump -U secondbrain -d secondbrain --format=custom --no-owner --no-privileges \
  > "$file.partial"

# A dump pg_restore cannot list is not a backup.
docker compose exec -T postgres pg_restore --list < "$file.partial" > /dev/null
mv "$file.partial" "$file"
( cd "$OUT_DIR" && sha256sum "$(basename "$file")" > "$(basename "$file").sha256" )
echo "OK: $(du -h "$file" | cut -f1)  $file"

# Keep the newest $KEEP dumps (and their checksums).
if [[ "$KEEP" =~ ^[0-9]+$ ]] && (( KEEP > 0 )); then
  ls -1t "$OUT_DIR"/secondbrain-*.dump 2>/dev/null | tail -n +"$((KEEP + 1))" | while read -r old; do
    rm -f -- "$old" "$old.sha256"
    echo "Removed old backup $old"
  done
fi
