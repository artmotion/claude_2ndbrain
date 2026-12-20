# Postgres for the Compose bundle: the official PostgreSQL 18 image on Debian 13,
# with three changes that remove most of its scanner findings (same approach as
# the yazio stack's postgres image).
#
# Not pinned by digest on purpose: `docker compose build --pull` (see
# deploy/compose/README.md) brings the newest 18.x on the same Debian release.
# The Debian release stays pinned (`-trixie`): a new glibc can change the text
# sort order, and indexes built under the old one then need a REINDEX.
FROM postgres:18-trixie

# 1. Debian security updates that landed after the image was built.
# 2. GnuPG goes: the image needs it only to verify its own apt sources at build
#    time, never to run the database.
# 3. gosu is replaced by a shell shim around util-linux's setpriv (./gosu).
#    gosu is a Go binary built with an old Go release and carried every fixable
#    CRITICAL and HIGH finding of the official image besides the Debian ones
#    (Trivy, 2026-12-13). Unlike the yazio image this one still STARTS AS ROOT:
#    the entrypoint then fixes the ownership of the bind-mounted data directory
#    (data/db_volume, also on Docker Desktop) and drops to `postgres` through
#    the shim, exactly as it did through gosu. That is its only use of gosu.
RUN apt-get update \
 && apt-get -y upgrade \
 && apt-get purge -y --auto-remove \
      gnupg gnupg-l10n gpg gpg-agent gpgconf gpgsm dirmngr pinentry-curses \
 && rm -rf /var/lib/apt/lists/* /usr/local/bin/gosu
COPY --chmod=0755 gosu /usr/local/bin/gosu
# Fail the build if the shim cannot drop privileges here.
# (CRs stripped first: a Windows checkout with CRLF gives "/bin/sh^M: not found".)
RUN sed -i 's/\r$//' /usr/local/bin/gosu \
 && [ "$(gosu postgres id -un)" = postgres ] \
 && [ "$(gosu postgres sh -c 'grep ^CapEff /proc/self/status' | awk '{print $2}')" = 0000000000000000 ]
