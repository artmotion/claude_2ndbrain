# Deploying the 2ndBrain server

The server (`app/apps/server`) is a self-hostable Node + Postgres service: a Hono
HTTP API and the Hocuspocus sync WebSocket, both served on a single public port.
This guide covers running it with Docker Compose on your own machine (a PC, a NAS such as unraid), reachable from the internet through a Cloudflare Tunnel.
Everything here is optional. The desktop app works fully offline with no server
at all; a server adds multi-device sync and real-time collaboration.

## Ports

The server binds one HTTP port (`PORT`, default `3010`) that serves the
REST/auth API, the per-note sync WebSocket at `/sync` and the vault channel at
`/vault-sync`. That is the only port a deployment needs to expose, and the only
one the desktop app (0.1.42+) ever dials — it derives both WebSocket URLs from
the server URL by appending the path, whatever the port. `HOCUSPOCUS_PORT`
(default `3011`) still listens for anything else that dials the dedicated
Hocuspocus port directly, but nothing in this repo needs it reachable.

> Desktop builds before 0.1.42 bumped an explicit `:3010` in the server URL to
> `:3011` for per-note sync. On a single-port deploy that port is unreachable,
> so folder structure synced while note content never uploaded (issue #79).
> Update the app; no server change is needed.

## Run it with Docker Compose

Everything lives in [`deploy/compose/`](../deploy/compose): Postgres 17, a
one-shot migration job and the server, all on Debian-based images (no Alpine).

```bash
cd deploy/compose
cp .env.example .env    # POSTGRES_PASSWORD, JWT_SECRET, BETTER_AUTH_URL, ADMIN_PASSWORD
docker compose up -d --build
docker compose ps       # postgres + server: healthy
```

- **Data** lives in `data/` at the project root (git-ignored): `data/db_volume`
  holds Postgres (notes, accounts, permissions and, by default, attachments).
  Override with `DB_VOLUME`. Back up `db_volume`.
- **Port:** the server listens on 3010 inside the container; `PUBLIC_PORT`
  picks the host port and `BIND_ADDR` the host address (default `127.0.0.1`).
- **Updating:** `git pull && docker compose up -d --build`; migrations run
  before the server starts.

> **Postgres data is tied to the C library.** Text sort order comes from libc,
> so a data directory created by one image family (e.g. the old Alpine/musl
> images) must not be reused by another (Debian/glibc): text indexes could
> silently return wrong results. Moving between families means
> `pg_dump` → fresh `db_volume` → restore.

## Accounts: the admin panel

There is no self sign-up. You create every account in the admin panel at
`<BETTER_AUTH_URL>/admin`, and people then sign in from the desktop or iPad
app.

- Set `ADMIN_PASSWORD` (at least 12 characters) in `.env`. Without it the panel
  is switched off and `/admin` answers 404. Read it back from the running
  container with `docker compose exec server printenv ADMIN_PASSWORD`.
- The panel lists users (vaults, last activity), creates users, sets a new
  password (signing the user out everywhere), disables / re-enables an account
  (a disabled account cannot sign in by any route, Google included), deletes
  an account (refused while the user owns a vault) and adds a user to a vault
  as member or admin.
- Protection: constant-time password check, 5 failed logins per IP per
  15 minutes, a signed HttpOnly `SameSite=Strict` cookie scoped to `/admin`
  (12 hours; changing `ADMIN_PASSWORD` signs every admin session out), an
  origin check on every form, no scripts on the page. It is reachable through
  the tunnel like the API, so pick a long random password.
- Google sign-in (optional) only signs in an account that already exists with
  that email; it never creates one. Inviting an address that has no account
  answers "no account on this server yet".

## Reach it from the internet: Cloudflare Tunnel

A [Cloudflare Tunnel](https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/)
gives the server a public HTTPS hostname without opening ports on your router.
The desktop and iPad apps require HTTPS for anything but `localhost`, and the
tunnel provides it.

The tunnel is managed with the `cloudflared` CLI on any machine (Windows:
`winget install --id Cloudflare.cloudflared`); the domain must be on Cloudflare.

1. Log in once and pick the domain (writes `cert.pem` to `~/.cloudflared/`):
   `cloudflared tunnel login`
2. Create the tunnel (prints its UUID and writes `~/.cloudflared/<UUID>.json`):
   `cloudflared tunnel create 2ndbrain`
3. Point a hostname at it (creates the proxied CNAME):
   `cloudflared tunnel route dns 2ndbrain notes.example.com`
4. Copy `<UUID>.json` into `deploy/compose/cloudflared/`, and copy
   `cloudflared/config.yml.example` to `cloudflared/config.yml` with your UUID
   and hostname. Both are git-ignored; the JSON is the tunnel's secret.
   The ingress service is `http://server:3010` when cloudflared runs in this
   Compose stack, or `http://localhost:<PUBLIC_PORT>` when it runs on the host.
5. Set `BETTER_AUTH_URL=https://notes.example.com` in `.env` and start with
   `docker compose --profile tunnel up -d`. `docker compose logs cloudflared`
   should show four registered connections.
6. In the app, sign in with `https://notes.example.com` as the server (or bake
   it into your builds with the `SERVER_URL` repository variable).

Cloudflare passes the real client address in `CF-Connecting-IP`; the server's
rate limits (sign-in, admin login) use it.

## Environment variables

| Variable | Required | Default | Notes |
|---|---|---|---|
| `DATABASE_URL` | yes | `postgres://context:context@localhost:5439/context` | Postgres connection string. |
| `PG_POOL_MAX` | no | `30` | Postgres connections this instance pools. Keep the total across all instances under the server's `max_connections`; a pool below `BACKFILL_CONCURRENCY` lets one vault reconnect starve the HTTP routes. |
| `JWT_SECRET` | yes | dev-only insecure default | Better Auth crypto **and** sync JWT signing. Generate with `openssl rand -base64 32`. Rotating it invalidates all sessions and sync tokens. |
| `BETTER_AUTH_URL` | yes | `http://localhost:3010` | Public base URL (your tunnel hostname, `https://…`) used for auth links (password reset, invitations). Must match the URL clients actually use. |
| `ADMIN_PASSWORD` | for the admin panel | unset | Password for `/admin`, at least 12 characters. Unset or shorter ⇒ the panel is off (404). |
| `PORT` | no | `3010` | HTTP API port. Serves the sync WebSocket at `/sync` too. This is the only port a deployment needs to expose. |
| `HOCUSPOCUS_PORT` | no | `3011` | Legacy dedicated Hocuspocus port, used in local dev and by older clients. Not required in production. |
| `SYNC_TOKEN_TTL_SECONDS` | no | `600` | Per-doc sync JWT lifetime. |
| `COMPACTION_THRESHOLD` | no | `50` | Number of pending CRDT updates before the server compacts into a snapshot. |
| `CORS_ORIGINS` | no | unset | Comma-separated list of allowed origins, if you serve a web client from a different origin. |
| `OPENAI_API_KEY` | no | unset | Optional upgrade path for semantic search embeddings; the server works fully offline without it. |
| `REDIS_URL` | no | unset | **Multi-instance only.** Unset ⇒ single-instance (in-memory fanout), which is the default and covers hundreds of concurrent users. Set ⇒ the vault replication channel and the Hocuspocus editing path both fan out via Redis so N instances stay consistent (spec 05 §5). |
| `BACKFILL_CONCURRENCY` | no | `6` | Max docs streamed concurrently to a freshly-connected vault subscriber. |
| `VAULT_SYNC_PATH` | no | `/vault-sync` | WebSocket path for the background vault replication channel (served on `PORT`). |
| `BATCH_MAX_NOTES` | no | `200` | Items one `POST /api/vaults/:id/notes/batch` may carry. Past it the request is refused with `batch_too_large`; the desktop chunks to this number. |
| `BATCH_MAX_FOLDERS` | no | `500` | Same, for `folders/batch`. Higher than notes because a folder row is cheaper — no per-item permission walk on a resolved parent. |
| `BATCH_MAX_FILES` | no | `200` | Same, for `files/batch`. |
| `BATCH_MAX_DOCS` | no | `100` | Items one `POST /api/vaults/:id/docs/batch` (CRDT content push) may carry. |
| `BATCH_MAX_DECODED_BYTES` | no | `4194304` | Total **decoded** update bytes one `docs/batch` may carry (4 MiB). The route also takes a 16 MB body limit; this is the heap bound behind it. |
| `BOOTSTRAP_MAX_PAGE_BYTES` | no | `4194304` | Byte budget for one bootstrap page (4 MiB). A single doc larger than a page ships alone rather than being refused. |
| `BOOTSTRAP_MAX_PAGE_DOCS` | no | `100` | Doc budget for one bootstrap page (docs download newest-edited first). |
| `BOOTSTRAP_CONCURRENCY` | no | `4` | Bootstrap pages built at once across this instance. Past it a page request answers 503 + `Retry-After` (`bootstrap_busy`). Raise only alongside the container's memory: a page is merged and gzipped in heap before a byte is sent. |
| `BOOTSTRAP_TTL_HOURS` | no | `24` | How long a bootstrap session's materialised doc list stays valid. Past it a page request answers 410 `session_expired` and the client re-POSTs with a fresh `have`. |
| `BLOB_STORAGE` | no | `postgres` | Where attachment BYTES live: `postgres` (zero config) or `s3`. See [Attachments storage](#attachments-storage). An unrecognised value, or `s3` with an incomplete bucket config, is a fatal startup error. |
| `MAX_BLOB_BYTES` | no | `26214400` | Hard ceiling for one attachment on the Postgres provider, in bytes (25 MB). A heap bound, not a taste one — that provider buffers the whole value, ~3.7x, in a 512 MB heap. Raise it only alongside the container's memory. |
| `MAX_INFLIGHT_UPLOAD_BYTES` | no | `2 × MAX_BLOB_BYTES` | Total upload-body bytes admitted at once. Beyond it uploads queue, then shed with 503. Never lower than `MAX_BLOB_BYTES`. |
| `MAX_BLOB_BYTES_DIRECT` | no | `524288000` | Ceiling for one attachment on S3 (500 MB). A product decision, not a heap bound: the bytes never enter this process. Per-category caps still apply. |
| `BLOB_MIME_ENFORCE` | no | `reject` | `reject` answers 415 for a Content-Type 2ndBrain does not know; `warn` logs and stores it. Use `warn` first on an existing server to see what enforcement would refuse. |
| `BLOB_PENDING_TTL_MINUTES` | no | `60` | How long an abandoned upload holds its content's dedupe slot before the sweep removes it. Always on, every 15 minutes, serialized across instances by an advisory lock. |

| `BLOB_GC_ENABLED` | no | `false` | Delete stored attachments no note references any more. **Off by default** — see [Attachment garbage collection](#attachment-garbage-collection). The deletion *queue* (objects whose row a vault or org delete already removed) is always on and is not affected by this. |
| `BLOB_GC_ORPHAN_DAYS` | no | `30` | How long an unreferenced attachment must have existed before it is collectable. An attachment is uploaded before the note embedding it is written, and that note may arrive days later from a device that was offline. |
| `BLOB_GC_INTERVAL_MS` | no | `21600000` | Minimum gap between orphan sweeps (6 h). The GC ticks every 15 minutes for the always-on sweeps; this rate-limits the orphan pass on top of that. |
| `BLOB_GC_MAX_DELETES_PER_RUN` | no | `200` | Hard ceiling on deletions in one orphan sweep — the blast radius if the reference table is wrong. |
| `S3_BUCKET` | with `s3` | unset | Bucket name. Create it first — the server never does. |
| `S3_ACCESS_KEY_ID` | with `s3` | unset | Access key. |
| `S3_SECRET_ACCESS_KEY` | with `s3` | unset | Secret key. Set via env only, never committed. |
| `S3_REGION` | no | `us-east-1` | AWS region. Cloudflare R2 wants `auto`. |
| `S3_ENDPOINT` | no | unset | Unset ⇒ real AWS S3. R2: `https://<account-id>.r2.cloudflarestorage.com`. MinIO: your host. |
| `S3_FORCE_PATH_STYLE` | no | `false` | `true` for MinIO and anything else without bucket-per-subdomain DNS. |
| `S3_KEY_PREFIX` | no | unset | Path prefix for NEW object keys (`<prefix>/vaults/<vaultId>/<sha256>`), so two deployments can share one bucket. Leading/trailing slashes are stripped; `..` is a fatal startup error. Rows store the full key, so changing it never strands existing objects. |
| `S3_PRESIGN_UPLOAD_TTL_SECONDS` | no | `900` | Lifetime of an upload URL. Also the lifetime of the Postgres provider's signed same-origin PUT. |
| `S3_PRESIGN_DOWNLOAD_TTL_SECONDS` | no | `300` | Lifetime of a download URL. |
| `S3_PROXY_DOWNLOADS` | no | `false` | `true` streams downloads through this server instead of redirecting to the bucket. Needed when clients cannot reach the bucket (a MinIO on a private subnet); costs egress twice. |

Notes, embedded attachments and standalone files all sync, with no storage cap.
Attachment bytes use the configured blob provider (Postgres or S3-compatible storage,
including R2); Markdown retains portable attachment links rather than inline binary data.
| `S3_CHECKSUM_MODE` | no | `auto` | `auto` \| `sha256` \| `md5` \| `none`. `auto` = sha256 on real AWS, md5 against any custom endpoint (R2 implements only `Content-MD5`). |
| `S3_MULTIPART_THRESHOLD_BYTES` | no | `104857600` | Where a single PUT becomes a presigned multipart upload (100 MB, AWS's own threshold). |
| `S3_MULTIPART_PART_BYTES` | no | `16777216` | Bytes per multipart part (16 MB). Raised automatically if an object would need more than 10 000 parts. |
| `DEEP_LINK_SCHEME` | no | `secondbrain` | URL scheme of the desktop app the server's pages bounce into. Set `secondbrain-staging` on the server behind the Staging app so production and staging links open the right app on a machine that has both. |
| `EMAIL_FROM` | for email | unset | **Outbound email (optional).** Sender address, e.g. `2ndBrain <no-reply@example.com>`. With this and ONE transport below, password reset ("Forgot password?") and invitation emails switch on. Unset ⇒ email off and none of those is offered (invitations are shared as a link instead). |
| `SMTP_URL` | one transport | unset | Any SMTP server: `smtp://user:pass@host:587` (STARTTLS) or `smtps://user:pass@host:465` (TLS). |
| `RESEND_API_KEY` | one transport | unset | [Resend](https://resend.com) API key — the HTTPS alternative to SMTP. |
| `EMAIL_TRANSPORT` | no | inferred | Force `smtp` \| `resend` \| `log` \| `memory` instead of inferring from the credential set. `log` prints emails to stdout (local dev); `memory` is the test suite's; both are refused in production. |

See `app/apps/server/.env.example` for the same list with inline comments.

## Attachments storage

Images, PDFs and every other file dropped into a note are **attachments**. Their
bytes have to live somewhere, and there are two answers.

**Postgres (the default, and nothing to configure).** The bytes are a column of
the `blobs` table: one database, one backup, no bucket, no credentials. This is
the right choice for most self-hosts. Its ceiling is `MAX_BLOB_BYTES` (25 MB per
file) and that number is a **heap bound**, not a policy — `node-postgres` has no
binary parameter protocol, so an N-byte attachment costs roughly 3.7N of this
process's memory at peak. Raising it without raising the container's memory is
how you get an OOM under two concurrent uploads.

**S3-compatible object storage (`BLOB_STORAGE=s3`).** AWS S3, Cloudflare R2,
MinIO, or anything else that speaks the same API. Clients upload and download
**straight to the bucket** through short-lived presigned URLs, so a 500 MB video
never passes through this server: the request it handles is a few hundred bytes
of JSON. Files over `S3_MULTIPART_THRESHOLD_BYTES` (100 MB) upload as presigned
multipart, so a failure costs one part rather than the whole transfer.

The provider is recorded on **every blob row at upload time**, never read from
the environment at download time. Switching `BLOB_STORAGE` back to `postgres`
therefore leaves everything written while S3 was on fully readable; it only
changes where the NEXT attachment goes. (Moving existing bytes between the two
is a separate migration script, and is not part of this release.)

### Turning S3 on

Create the bucket first — the server never creates one — then set:

```bash
BLOB_STORAGE=s3
S3_BUCKET=your-bucket
S3_ACCESS_KEY_ID=...
S3_SECRET_ACCESS_KEY=...
```

plus the endpoint bits for your provider:

| Provider | Settings |
|---|---|
| **AWS S3** | Leave `S3_ENDPOINT` unset; set `S3_REGION` to the bucket's real region. |
| **Cloudflare R2** | `S3_REGION=auto`, `S3_ENDPOINT=https://<account-id>.r2.cloudflarestorage.com` |
| **MinIO** | `S3_ENDPOINT=https://your-minio-host`, `S3_FORCE_PATH_STYLE=true` |

Two deployments (staging and production, say) can share one bucket by giving
each a different `S3_KEY_PREFIX` — set `S3_KEY_PREFIX=staging` on the staging
server and leave it empty in production, and neither one's keys can land on the
other's.

The server **fails closed**: `BLOB_STORAGE=s3` with any of the three required
vars missing is a fatal startup error naming what is absent, not a silent
fallback to storing bytes in the database.

The Compose bundle does not ship an object store: add `BLOB_STORAGE: s3` and
the `S3_*` variables to `x-server-env` for a bucket you run or rent. The endpoint you sign has to be
one your CLIENTS can reach, which is not the same as one the server can reach.

### Bucket CORS

Only needed if a **browser context** uploads directly — a webview fallback, or a
future web client. The desktop app's own transport is a native HTTP client and
sends no `Origin`, so a bucket with no CORS config works fine for it.

```json
[
  {
    "AllowedOrigins": ["tauri://localhost", "http://tauri.localhost", "https://your-app-origin"],
    "AllowedMethods": ["GET", "PUT", "HEAD"],
    "AllowedHeaders": ["content-type", "content-length", "content-md5"],
    "ExposeHeaders": ["etag"],
    "MaxAgeSeconds": 3000
  }
]
```

`ExposeHeaders: ["etag"]` is not optional for multipart: the client has to read
each part's `ETag` to complete the upload, and a browser hides it otherwise.

### Troubleshooting

| Symptom | Cause |
|---|---|
| `getaddrinfo ENOTFOUND your-bucket.your-host` | Path-style addressing is off. Set `S3_FORCE_PATH_STYLE=true` (MinIO and most self-hosted gateways). |
| Every upload 403s with `SignatureDoesNotMatch`, immediately | Clock skew. Presigned URLs are signed against **this server's** clock; more than ~15 minutes from the bucket's and every signature is rejected. Run NTP. |
| Every upload 403s, and the URL contains `x-amz-checksum-sha256` | You set `S3_CHECKSUM_MODE=sha256` against a non-AWS endpoint. R2 implements only `Content-MD5`. Use `auto` (the default) or `md5`. |
| Uploads fail with `InvalidRequest` / an XML checksum error on an older MinIO | Update MinIO, or check you have not overridden the client's checksum settings — the server already sets `WHEN_REQUIRED` on both sides, which is what older gateways need. |
| Downloads 404 in a browser but work in the app | The signed `S3_ENDPOINT` is an address only the server can reach (e.g. `http://minio:9000`). Use a client-reachable address, or set `S3_PROXY_DOWNLOADS=1`. |
| A blob answers **503 `storage_unavailable`** | The row says `s3` and this build has no bucket configured. Never a 404 on purpose: a 404 tells the desktop the file is gone and it re-uploads every byte. |
| Attachments upload but never appear for teammates | The upload finished but `complete` never ran, leaving the row `pending`. Pending rows are invisible by design and are swept after `BLOB_PENDING_TTL_MINUTES`. |

### Attachment garbage collection

Three sweeps run inside the server on one timer, each serialized across
instances by a Postgres advisory lock. Two are always on and need no
configuration:

- **Abandoned uploads.** A `blobs` row is created at `intent`, before any byte
  moves, and holds its content's dedupe slot. A client that quits mid-upload
  leaves it `pending`; after `BLOB_PENDING_TTL_MINUTES` the row and its object
  go.
- **The deletion queue.** Deleting a vault, deleting an organization, or calling
  `DELETE /api/blobs/:id` removes `blobs` rows — two of those through a database
  cascade that runs no application code at all. A trigger records the
  provider and key of every non-Postgres row as it goes, and the sweep removes
  the objects. Nothing is lost if the bucket is briefly unreachable: the queue
  retries with exponential backoff and keeps a `last_error` for anything it
  eventually gives up on.

The third, **orphan collection**, is off unless you set `BLOB_GC_ENABLED=true`.
It deletes an attachment that no note references any more — the only sweep that
removes something a user made. It decides from a table derived from note text,
so it is wrapped in guards: a vault with no indexed notes is skipped entirely, a
vault whose references have never been built is rebuilt and re-asked rather than
swept, nothing younger than `BLOB_GC_ORPHAN_DAYS` is eligible, and no run
deletes more than `BLOB_GC_MAX_DELETES_PER_RUN`. Every deletion is logged:

```
[blob-gc] orphan removed: blob=<id> vault=<id> path=attachments/… size=…
```

Turn it on after a full re-index has run, and read those lines before the next
sweep six hours later.

### Moving existing attachments to S3

Flipping `BLOB_STORAGE=s3` only changes where NEW attachments go. Everything
already uploaded keeps `storage_provider = 'postgres'` and keeps being served
from the database — correct (a blob is always read through the provider recorded
on its row) and also why the database stays large.

`pnpm run blobs:migrate` moves them. It is **never automatic** and is not part
of a deploy: two phases, with you in between. Run it with the server's own
environment (it needs `DATABASE_URL` and the same `BLOB_STORAGE=s3` bucket
configuration; inside the container it is `node dist/scripts/migrate-blobs.js`).

```bash
# 1. See what would move. Changes nothing.
pnpm run blobs:migrate -- --copy --dry-run

# 2. Write the objects. Re-hashes every blob's bytes and refuses to move any row
#    whose content disagrees with its recorded sha256; verifies each object with
#    a HEAD; records `storage_key` ONLY — the provider stays `postgres`, so this
#    phase does not change how a single byte is read and is undone by clearing
#    the column.
pnpm run blobs:migrate -- --copy

# 3. Confirm downloads still work (they are still coming from the database).

# 4. Flip the verified rows and release their bytes. Re-checks that each object
#    is still there at the right size first, because after this the database
#    copy is gone.
pnpm run blobs:migrate -- --cutover
```

Flags: `--dry-run`, `--vault <id>` (one note collection), `--batch <n>` (rows
per page, default 50), `--limit <n>`, `--sleep-ms <n>` (pause between rows, to
keep a live database responsive). Both phases are idempotent and re-runnable;
the process exits non-zero if any row failed or any hash mismatched, so you can
script them and stop on the first phase that did not go cleanly.

**Reclaiming the disk.** Nulling a `BYTEA` column does not shrink the database
file. Postgres marks the old row versions dead and reuses the space for future
inserts; to give it back to the filesystem you need either `VACUUM (FULL)
blobs` — which takes an `ACCESS EXCLUSIVE` lock, i.e. downtime proportional to
the table — or [`pg_repack`](https://reorg.github.io/pg_repack/), which does the
same online at the cost of an extension and roughly double the table's disk
while it runs. Neither is run for you.

### Rolling it out

Staging first, always. The check that matters is a real round trip: upload a
video larger than `MAX_BLOB_BYTES` (so it can only have gone direct to the
bucket) from a packaged app, confirm a second device downloads it, and watch the
server's RSS stay flat while it transfers.

## Outbound email (password reset, invitations)

Email is opt-in, on the same pattern as Google sign-in: leave it unconfigured
and the server never tries to send anything — the desktop hides "Forgot
password?", `POST /api/auth/request-password-reset` answers 400, and Members
offers **Copy link** on each invitation so an admin can paste it into chat.
Configure `EMAIL_FROM` plus either `SMTP_URL` or `RESEND_API_KEY` and three
things switch on together:

- **Password reset** — "Forgot password?" in the app (and on `/oauth/login`)
  emails a single-use link, valid for one hour, to `<BETTER_AUTH_URL>/reset-password`,
  a page this server renders itself; setting the password there bounces back
  into the app's sign-in card. Setting a new password signs out every other
  session. The request reports what happened — sent, no account for that
  address on this server, or the provider's error — rather than a neutral
  "check your inbox" (accounts belong to people the server owner created, and
  naming a wrong-server mistake matters more than hiding which addresses exist).
  An account created through Google has no password; the same flow lets it set one.
- **Invitation emails** — inviting a teammate emails them a link to
  `<BETTER_AUTH_URL>/invite/<id>`, which opens the desktop app on that
  invitation: sign in with the invited address (the account must exist; create it
  in the admin panel first) and they land in the
  vault. Members says "Invitation emailed" only once the provider accepted the
  message; if it refused, the reason is shown with the link to share instead.
  Inviting an address that is already pending re-sends. A teammate who was
  invited by email but joins with the vault's **join code** ends up in the same
  state — the invited role, invitation marked accepted.
- **Bug reports** — set `BUG_REPORT_EMAIL` to the inbox that should receive
  them, and the desktop shows a bug icon beside the account name in the sidebar.
  Signed-in people describe the problem and, optionally, attach app details
  (version, OS, server, vault, sync status); the email's Reply-To is the
  reporter. Limited to 5 reports per account per hour. Unset, the icon is
  hidden — reports from your users never go anywhere you did not choose.

Links are built from `BETTER_AUTH_URL`, so it must be the address people can
reach from outside. A half-configured setup (a transport without `EMAIL_FROM`,
or the other way round) is a startup error on purpose: offering reset links
that never arrive is worse than offering none.

**No email and someone is locked out?** From the server's shell, with the
server's environment (`DATABASE_URL`):

```bash
cd app/apps/server
pnpm run set-password -- someone@example.com                # prints a generated password
pnpm run set-password -- someone@example.com --password '…'  # or set a chosen one
```

It writes a fresh argon2id hash (creating the credential for a Google-only
account) and revokes the account's live sessions. In Docker, run the compiled
copy inside the container: `docker exec -it <container> node dist/scripts/set-password.js someone@example.com`.

## Point the desktop app at your server

An account belongs to **one server**, and there is no hosted service to fall
back on, so the app always knows which server it is about to post a password to.

**Build your server in.** Set `VITE_SERVER_URL=https://notes.example.com` when
building the desktop app and every install starts pointed at your server. In
this repository's GitHub Actions builds, set the repository variable
`SERVER_URL` (Settings → Secrets and variables → Actions → Variables). Set
`VITE_BRAND_NAME` (desktop build) and `BRAND_NAME` (server env) to show your own
name instead of "2ndBrain".

**On first run** of a build without a server, the sign-in dialog opens on
*"Connect to your server"*: it asks for the URL and checks `GET <url>/health`
before it goes any further, so a typo is one inline sentence instead of a
`Load failed` three screens later. The sign-in form names the server it is about
to post to, with a **Change** link back.

**Later**, or on a device already signed in somewhere else: **Account settings →
Connection**. Same health check, same rules. Changing the server is a de-facto
sign-out — sessions are stored per server in the OS keychain — so the app lands
on that server's session, or signed out if it has none.

**Send one link instead of dictating a URL.** Your server serves

```
https://<your-server>/open/connect
```

which is clickable in chat (a bare `secondbrain://` scheme is not) and bounces into
the app, where it asks the person to confirm before connecting. Nothing is
applied without that click: the link decides where a password gets posted, so it
is treated as untrusted input. Behind a reverse proxy with a path prefix, send
`https://<your-server>/<prefix>/open/connect` and have the proxy set
`X-Forwarded-Prefix` — that header is the only way the server can learn the
prefix, since a prefix left on the forwarded path does not match the route.

The page derives the address from the incoming request, honouring
`X-Forwarded-Proto` and `X-Forwarded-Host`, and falls back to `BETTER_AUTH_URL`
— so set that correctly (see the table above) if your proxy does not forward a
usable `Host`.

> **URLs accepted:** a bare host gets `https://` (never http, which would send
> credentials in the clear); an explicit `http://` is honoured for a LAN or
> localhost server; a path prefix is kept. **Packaged builds can only reach
> plain `http://` on `localhost` / `127.0.0.1`** — the webview's
> `connect-src` allows all `https:` but only loopback for `http:`, so a LAN
> server at `http://192.168.x.x:3010` needs TLS or an SSH tunnel.

## Keep the server current

The desktop app updates itself; your server does not. When the app needs something your server
does not offer yet, it shows a persistent notice at the bottom of the sidebar saying your backend is
behind. Sync keeps working on the older path where one exists, but some features stay off.

To clear it, update the server: pull the
latest code and rebuild the Docker image (with the Compose bundle, `git pull && docker compose up -d
--build`). Migrations run before the server starts. The notice disappears on the app's next check (within ten minutes, or at once after
a restart or reconnect).

The app decides from `GET /health`, which lists what the server supports:

```
curl https://<your-server>/health
{"ok":true,"version":"…","minDesktopVersion":null,"features":["notes-with-state","bootstrap-only","files-with-bytes"]}
```

A server that answers without `features` predates the list and counts as behind. A server the app
cannot reach is never reported as behind.

### Security updates

Every image in the bundle is Debian-based (glibc), never Alpine: the server
(`node:24-trixie-slim`), Postgres (`postgres:18-trixie`), Redis for HA
(`redis:8-trixie`) and the optional tunnel (`cloudflared`, distroless Debian 13).
The server image and the Compose bundle's Postgres image
(`deploy/compose/postgres/Dockerfile`) run `apt-get upgrade` when they are built,
so a rebuild picks up Debian's fixes even before the upstream images are
refreshed. The Postgres image also drops gosu (old Go build, most of the
official image's findings) for a `setpriv` shim, and GnuPG.

- **Rebuild and pull regularly**, at least monthly and after any security notice:
  `git pull && docker compose pull && docker compose build --pull && docker compose up -d`.
  `build --pull` rebuilds Postgres on the newest 17.x of the same Debian release
  and the server, both with current Debian packages; `pull` refreshes the
  images that are not built (`cloudflared`).
- **The Debian release of Postgres is pinned** (`-trixie`) on purpose. A new
  Debian release ships a new glibc, whose text sort order can differ; indexes
  built under the old one then need `REINDEX`. Change it only deliberately.
- **`cloudflared` is pinned to a release**, not `latest`: it holds the tunnel
  credentials and faces the internet, so a new version is taken on purpose.
  Dependabot (`.github/dependabot.yml`) proposes image, npm, Cargo and Actions
  updates weekly, each at least 7 days after it was published.
- **Audits:** `pnpm audit` (from `app/`) and `cargo audit` (from
  `app/apps/desktop/src-tauri/`). Accepted findings are listed with their reason
  in `app/apps/desktop/src-tauri/.cargo/audit.toml`; each says when it must go
  (none as of 2026-11-29).
- **Backups:** `deploy/compose/backup.sh` / `restore.sh` (Windows: `_backup_local.bat` /
  `_restore_local.bat` in the repo root) — see `deploy/compose/README.md` and `docs/plans/backup.md`.
- **Secrets never enter an image:** the root `.dockerignore` keeps every `.env`,
  `deploy/compose/cloudflared/` and `data/` out of the build context.

### Updating past migration 058 (AI connectors reconnect once)

Migration 058 moves the OAuth sign-in for AI connectors (a Claude custom
connector added with this server's `/api/mcp` URL) to better-auth 1.7. The old
connector registrations and their tokens cannot be carried over, so after this
update each such connector answers "authentication required" once: remove and
add it again in Claude (or use its Reconnect button), sign in, and pick the
vault. Nothing else changes: accounts, vaults, notes and minted `mcp_` tokens
keep working as before.

## Scaling & high availability (spec 05)

The default single-instance deploy scales to hundreds of concurrent users:
the cost of one edit is proportional to the number of people live in *that
vault* (a team), not your total user count, and the vault channel is a
stateless relay so server memory is bounded by docs being *edited*, not docs
that exist.

To go beyond one instance — for thousands of concurrent users, redundancy, or
zero-downtime **rolling deploys** — run several instances behind a load
balancer and set **`REDIS_URL`** on all of them:

- The **vault replication channel** fans out via Redis pub/sub, so a client can
  connect to any instance and still receive every authorized doc's updates.
- The **Hocuspocus editing path** uses the Redis extension, so the *same* doc
  edited live on two instances stays consistent.

No sticky sessions are required for the vault channel (it's a stateless relay);
the editing path is made instance-agnostic by the Redis extension. Clients
reconnect with jittered backoff, so a rolling deploy doesn't stampede.

A managed Redis (Upstash, ElastiCache, …) works; point every
instance at the same `REDIS_URL`. For local multi-instance testing, the server
compose file ships an optional Redis under the `ha` profile:

```bash
cd app/apps/server
docker compose --profile ha up -d redis   # host port 6389
REDIS_URL=redis://localhost:6389 pnpm run dev
```

Self-hosters who run a single instance need none of this — leave `REDIS_URL`
unset and the server behaves exactly as before (Postgres only).

### Self-hosted agent access

The Assistant is always available, with users’ own model keys; there is no plan
gate and no note cap (billing was removed from this fork, and the old
`SECONDBRAIN_DEPLOYMENT` setting with it).
