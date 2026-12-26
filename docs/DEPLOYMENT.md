# Deployment

HyScribe installs the way WordPress does: download an archive, extract it, open a browser. The difference is that there is no web server, PHP or extensions to install first. The archive holds one binary, and that binary runs itself as a service.

## Quickstart

```bash
curl -fsSLO https://github.com/hyscaler/HyScribe/releases/latest/download/hyscribe-latest-linux-amd64.tar.gz
tar -xzf hyscribe-latest-linux-amd64.tar.gz && cd hyscribe
./hyscribe service start      # asks: browser wizard or terminal wizard
```

On arm64 take `hyscribe-latest-linux-arm64.tar.gz`; on macOS, from the release after v0.1.0, `hyscribe-latest-darwin-arm64.tar.gz` (Apple Silicon) or `hyscribe-latest-darwin-amd64.tar.gz` (Intel), and read [macOS](#macos) first. On Windows, also from the release after v0.1.0, take `hyscribe-latest-windows-amd64.zip`, unzip it and run `hyscribe.exe service start` from the `hyscribe` folder; read [Windows](#windows) first.

With the browser wizard, the binary prints a URL and a one-time access secret. Open the URL, enter the secret, and follow the steps. When setup finishes the same process starts serving the site.

### A new site

With no WordPress site to take over, the wizard can make one. Create an empty database and a user with all privileges on it (MariaDB or MySQL), then at step 2 of the browser wizard tick "This is a new site", or answer `new` to the terminal wizard's first question. It asks for the database details, the site title, the first administrator (user name, password, email), whether to discourage search engines, and the site's address, and installs WordPress 7.2 as PHP's installer does ([ADR 0021](adr/0021-new-site-install.md)): the twelve core tables, the Hello world post and Sample Page, the Ipsum theme. The site starts in primary mode, since a new site is written to, and PHP WordPress can open the same database.

- The database must have no table with the prefix: the install stops and names them otherwise, and changes nothing. Use another database or prefix for a new site beside an old one
- An empty password makes one of 12 characters, shown once on the last page or in the terminal
- Pretty permalinks (`/%year%/%monthnum%/%day%/%postname%/`) are set, as PHP sets them when its own probe reaches the site; choose another structure in Settings, Permalinks. No notification mail is sent
- If a later check fails, the tables made are dropped again, so the same wizard can be run again

## Release artifacts

| Artifact | Contents |
| --- | --- |
| `hyscribe_<version>_<os>_<arch>.tar.gz` (`.zip` on Windows) | `hyscribe/` folder with the binary, `LICENSE`, `NOTICE`, `THIRD-PARTY-NOTICES`, `README.txt`, `.env.example` and the operator documentation in `docs/` |
| `hyscribe-latest-<os>-<arch>.tar.gz` (`.zip` on Windows) | Stable alias of the newest release, the equivalent of WordPress `latest.tar.gz` |
| `SHA256SUMS.txt` | Checksums for every archive |
| `hyscribe-sbom.cdx.json`, `hyscribe-sbom-darwin.cdx.json`, `hyscribe-sbom-windows.cdx.json` | CycloneDX SBOMs of the Linux, the macOS and the Windows binaries, which link a few different crates |
| Container image (optional) | `docker.io/hyscribe/hyscribe` and `ghcr.io/hyscaler/hyscribe`, tags `<version>`, `<major>.<minor>` and `latest`, for `linux/amd64` and `linux/arm64`: the Linux archives' binary on a minimal base, see [Container image](#container-image) |

`LICENSE` ships in every archive because the AGPL requires a copy of the license to accompany each distribution. `THIRD-PARTY-NOTICES`, written by `scripts/third-party-notices.sh` when the archive is built, holds the licences of what the binary embeds: WordPress's files and its themes, with where their source is, and every Rust crate it links, with the licence files each ships.

### Platforms

- Linux amd64 and arm64 (`linux_amd64`, `linux_arm64`), statically linked with musl so it runs on any distribution
- macOS 11 or later, Apple Silicon and Intel (`darwin_arm64`, `darwin_amd64`), from the release after v0.1.0: see below
- Windows 10, Windows Server 2016 or later on amd64 (`windows_amd64`, a `.zip`), from the release after v0.1.0: see below

### Container image

An optional, secondary distribution, for trying HyScribe with Docker on Linux, macOS and Windows ([docs/operators/docker.md](operators/docker.md); [ADR 0005](adr/0005-single-binary-distribution.md), amendment of 2026-11-27). Nothing in HyScribe needs Docker.

- **Built per published release, from its archives.** Publishing a release starts `.github/workflows/docker.yml`: `scripts/docker-image.sh` verifies the two Linux archives' build attestations and their lines in `SHA256SUMS.txt`, and `docker/Dockerfile` downloads them from the release against those SHA-256 sums and copies the binary, the licences and the docs onto Debian's `debian:trixie-slim`, pinned by digest, with Debian's CA certificates and the `nonroot` user (65532) added. Every `RUN` runs on the build platform, so the arm64 image is assembled on an amd64 machine without emulation, and the image's binary is the archive's byte for byte, which the workflow checks for both architectures
- **Reproducible while Debian's CA bundle is the same.** The timestamps come from the release's commit (`SOURCE_DATE_EPOCH`, BuildKit's `rewrite-timestamp`) and BuildKit's provenance, which records the build's own time, is left out: the workflow builds the image twice, the second time without cache, and compares the digests, then checks that the pushed digest is the one it checked. A Debian update of `ca-certificates` changes the digest, not the binary
- **The installation's folder** is the volume `/hyscribe`, named by `HYSCRIBE_HOME`; the binary is `/usr/local/bin/hyscribe`, outside it, so a new image upgrades the binary and keeps the data
- **Published** by that workflow's push job once the release is published: pushed to GitHub Container Registry with the workflow's own token, attested with `actions/attest-build-provenance`, then the same manifest copied to Docker Hub when its secrets are set (`DOCKERHUB_USERNAME`, `DOCKERHUB_TOKEN`; without them the job says so and goes on), so both registries serve the same digests. A manual run (`version`, a published release's tag, and `push`, off by default) builds and checks the image of that release, and pushes only when asked
- **Tested** by its check job before any push: run against the default install fixture as its own user, on a read only root filesystem with the data on a named volume (`scripts/docker-smoke-test.sh`): an existing site from the environment, then a new site through the browser wizard, a restart, and clean stops. The arm64 image is built and its binary checked, but not run: the runners have no arm64 machine and no emulation registered for containers

### macOS

The macOS archives hold the same files as the Linux ones: the plain binary in a `tar.gz`, with no installer, disk image or app bundle. They are built on macOS for each release, never cross-compiled, and each is installed and started by the release's smoke test before it is published.

- **Not signed by Apple.** The binaries carry no Developer ID signature and are not notarised yet; the linker's ad hoc signature is all they have. A copy fetched with `curl`, as in the quickstart, is not marked as downloaded and starts like any other program. A copy downloaded with a browser is quarantined, and `tar` passes that mark on to the files it unpacks; macOS then refuses to start the binary, saying it cannot verify it. Remove the mark with `xattr -d com.apple.quarantine hyscribe/hyscribe`, or try to start it once and then allow it under System Settings, Privacy & Security ("Open Anyway"). Verify the download first with `SHA256SUMS.txt` and `gh attestation verify`: until the binaries are signed, that is what says the file is the project's
- **Linked against the system.** A macOS binary cannot be fully static: it uses two libraries every macOS has (`libSystem` and `libiconv`) and nothing that has to be installed
- **Certificates.** Outbound HTTPS and the mail relay's TLS are checked against the bundle macOS ships in `/etc/ssl/cert.pem`. Certificates added to the Keychain are not read
- **Starting at boot.** As on Linux the service does not start at boot by itself. macOS's own way is a launchd job, which HyScribe neither writes nor documents yet
- **What is tested.** The release's smoke test (install, `service start`, `status`, a page of the default install, `stop`) runs for both architectures on macOS 15, the Intel binary under Rosetta on an Apple Silicon machine, and CI runs the tests that need no database there, for both architectures the same way. The full suite (the PHP and MariaDB oracle, coverage, the switch-back suite, screenshots, fuzzing) runs on Linux only, and no macOS release older than 15 is tested, so treat macOS as a platform for trying HyScribe and for development rather than for hosting

### Windows

The Windows archive is a `.zip` holding the same files as the others, the binary being `hyscribe.exe`: no installer and no MSI. It is built on Windows for each release with Visual Studio's compiler and linker, never cross-compiled, and installed and started by the release's smoke test before it is published.

- **Not signed.** The binary carries no Authenticode signature yet. A copy downloaded with a browser is marked as coming from the internet, and Windows SmartScreen may stop its first start with "Windows protected your PC"; after checking the download with `SHA256SUMS.txt` and `gh attestation verify`, choose "More info" and "Run anyway", or clear the mark first with PowerShell's `Unblock-File` on the zip before unzipping it ([install.md](operators/install.md), "On Windows")
- **Linked against the system.** The binary links Microsoft's C runtime in, so no Visual C++ redistributable is needed; it loads only libraries every Windows has
- **The service.** `service start` runs the server as a detached background process with no console window, as on the other systems: the same commands, the same pid file and the same guarantee that a stale pid file is never taken for a live server. Windows locks refuse reads, so the lock is held on `run/hyscribe.lock` beside `run/hyscribe.pid`. Windows has no signals: `service stop` asks the server to stop through a named pipe that only its own user, administrators and the system can write to, which the server takes as SIGTERM, and after 15 seconds tells it to exit at once, as SIGKILL; Ctrl-C at a foreground `hyscribe start` counts as SIGINT. It is not a Windows service, and nothing starts it at boot: a scheduled task at logon or startup running `hyscribe.exe service start` is Windows's way
- **Permissions.** Windows has no file modes, and HyScribe does not set or read access lists: `.env`, the session files, the logs and `run/` take the permissions of the folder they are in, and the check that refuses a `.env` other users can read does not run (Site Health says it could not check). Keep the `hyscribe` folder inside the account's own profile folder, which only that user, administrators and the system can open, or restrict it as [install.md](operators/install.md) shows
- **No administrator check.** On Linux and macOS HyScribe refuses to run as root. On Windows it cannot tell an administrator from an ordinary user without calls outside its safe code, so it does not refuse one: run it from an ordinary account
- **Database.** `DB_HOST` takes a host or `host:port` only: the database driver has no named pipes, Windows's local connections, so a socket is refused at start
- **Paths.** The folder layout is the same, with Windows's separators on disk. What HyScribe writes to the database keeps `/` as PHP writes it (`_wp_attached_file` and the rest). An upload or attachment path naming a file Windows cannot hold (a device name such as `CON` or `NUL`, a `:`, a trailing dot or space) is refused. File names compare without case on NTFS, as PHP's checks do there. Long paths work through the extended form Rust uses
- **Not measured on Windows.** Free disk space is not shown on Site Health
- **What is tested.** The release's smoke test (unzip, `service start`, `status`, a page of the default install, `stop`) runs on Windows Server 2025, and CI runs clippy and the tests that need no database there. The full suite runs on Linux only, so treat Windows as a platform for trying HyScribe and for development rather than for hosting

## What is inside the binary

Everything needed to serve a site, embedded at build time:

- HTTP server, setup wizard (terminal and browser), admin interface
- WordPress `wp-includes` scripts, styles and block library assets that themes and content reference
- A default block theme, so a fresh site renders without downloading anything
- Extension runtime (wasmtime)

Runtime dependencies: none, other than a reachable MySQL or MariaDB server. The test suite runs over both: MariaDB 11.8 and MySQL 8.4, the images `reference/default-install/db.sh` pins.

## Uploads in a bucket

`STORAGE=s3` or `STORAGE=azure` keeps uploads in an object store instead of `uploads/`, so instances that share a bucket need no shared disk ([operators/storage.md](operators/storage.md)). The service reads the keys at start and fails to start on a bad one. `./hyscribe storage check` tries the bucket, and `./hyscribe storage push`, `pull` and `verify` move and compare a site's files with it.

## Folder layout

The `hyscribe/` folder is the whole installation, just as the WordPress folder is for PHP WordPress. Everything HyScribe installs, generates or writes lives inside it, in a folder named for what it holds. The binary only creates these folders when first needed.

What the archive holds and the binary creates today:

```
hyscribe/
  hyscribe                    the binary
  LICENSE
  NOTICE
  THIRD-PARTY-NOTICES         licences of the embedded WordPress files, themes and crates
  README.txt
  .env                        configuration, written by the wizard (mode 0600)
  .env.example                every configuration key, documented
  docs/                       the operator documentation (docs/operators/ in the repository)
  logs/                       hyscribe.log and rotated logs; setup-secret while setup mode runs in the background
  sessions/                   login sessions, one file per user (ADR 0011)
  run/                        hyscribe.pid
```

Created by the feature that needs it:

```
hyscribe/
  plugins/                    installed plugins, one folder per WordPress slug (M6)
    contact-form-7/
      hyscribe.ext.toml       manifest
      extension.wasm          the component, compiled in memory when loaded (ADR 0022)
      public/                 css, js, images (served at /wp-content/plugins/contact-form-7/)
      templates/
      languages/
      faults.txt              the extension's last faults and whether it is disabled (ADR 0022); absent while it has none
      visitor-faults.txt      how many of its faults came in the requests of people who may not manage plugins, and the last; absent while there is none
      grants.txt              each permission approved or refused, with when and by whom (ADR 0032); absent until decided
      origin.txt              who signed the package and its SHA-256, and a revocation once the registry revokes it (ADR 0024)
  themes/                     installed themes, one folder per WordPress slug (M6, M7)
    twentytwentyfive/
      hyscribe.ext.toml
      extension.wasm          only if the theme has logic
      theme.json
      templates/  parts/  patterns/
      public/                 style.css, fonts, images (served at /wp-content/themes/twentytwentyfive/)
  languages/                  core and site translations (.mo, .json) (M9)
  uploads/                    media for new sites (served at /wp-content/uploads/) (M5, MVP phase 6)
  packages/                   installed .hyx archives kept for rollback, each with its .minisig signature when it had one (ADR 0024)
  registry/                   the hosted registry's key list and index, verified, with their signatures and the highest serials accepted in state (ADR 0024)
  reports/                    compatibility reports from the wizard and `doctor` (M2)
  cache/                      safe to delete
    object-cache.stamp        the object cache's stamp, which tells other HyScribe processes of a write (ADR 0026)
    pages/                    visitors' pages as served, under the SHA-256 of their address, emptied at each start (ADR 0027)
```

Naming rules:

- Plugin and theme folders use the WordPress slug they replace (`contact-form-7`, not `hyscribe-contact-form`), so `active_plugins`, `template` and `stylesheet` resolve to folders the same way they do in WordPress
- Public URLs keep their WordPress paths (`/wp-content/plugins/<slug>/...`, `/wp-content/themes/<slug>/...`, `/wp-content/uploads/...`), so links already stored in post content keep working; the folders on disk are simply named without the `wp-content` prefix

### Existing sites

Extract HyScribe anywhere (next to the WordPress folder is simplest). Plugins, themes, translations, cache, logs and reports all live in `hyscribe/`. The only thing left in place is the existing media library: `.env` records the path to the existing `wp-content/uploads`, because moving it would break the switch back to PHP WordPress. Theme files not shipped in a theme package (for example images in an untouched child theme) fall back to the existing `wp-content/themes/<slug>/`.

### New sites

Everything, including `uploads/`, is in `hyscribe/`. The wizard records `upload_path` so PHP WordPress can find the media if the site ever moves to it.

## Configuration

- `.env` in the binary's folder, written by the wizard; `.env.example` documents every key
- Real environment variables always win over `.env`, so containers and CI can inject settings
- Main keys: database connection (`DB_HOST` may name a Unix socket as `wp-config.php` does, `localhost:/run/mysqld/mysqld.sock`, and `DB_PORT` is then not used; only `localhost` takes a socket, as for PHP's `mysqli`; not on Windows), TLS: `DB_SSL_MODE` (`preferred` by default, encrypted when the server offers it; `required`, `verify-ca`, `verify-identity`) and `DB_SSL_CA`, the authorities a verify mode checks the server's certificate against, table prefix, `DB_READ_USER` and `DB_READ_PASSWORD` (optional: a database user granted only `SELECT`, which then serves every read and all of shadow mode, so a fault in the read path cannot write even in primary mode; without it reads use the main user on a read only session, ADR 0010), `DB_EXTENSION_USERS` (`off` by default; an opt-in: with `auto`, where the main user may create users and grant on the database, each active extension with a `[database]` grant gets a database account of its own holding its tables alone, its password in memory only; `on` stops the start without them; accounts an earlier `auto` made stay until dropped, and the start log names them; on MariaDB none are made while a password check plugin is loaded, and on MySQL none over a TCP connection without TLS, which the start log says; ADR 0025), `UPLOADS_DIR` (existing sites only; the wizard takes it from a literal `UPLOADS` in `wp-config.php`, relative to the WordPress folder as `wp_upload_dir()` takes it), auth keys and salts (read from `wp-config.php` or generated), `BIND_HOST`, `PORT`, `BEHIND_PROXY`, `TRUSTED_PROXIES` (the peers `X-Forwarded-For` is believed from, loopback by default), `REQUEST_TIME_LIMIT` (seconds a request may run before it answers 503 and its unfinished write rolls back, 30 by default), `REGISTRATION_LIMIT_ADDRESS` (accounts per client address and hour by registration, 3 by default, `-1` for no cap), `MODE` (`shadow` or `primary`), `WP_HOME` and `WP_SITEURL` (override the stored home and site addresses, as the WordPress constants do), `REST_PUBLIC_USERS` (`on` by default; `off` answers visitors of the public users REST endpoint as a site where no user has published posts), `DISALLOW_UNFILTERED_HTML`, `ALLOW_UNFILTERED_UPLOADS` and `MULTISITE` (the capability constants, see below), `LOGIN_LIMIT_ADDRESS`, `LOGIN_LIMIT_ACCOUNT` and `LOGIN_LIMIT_WINDOW` (the login rate limits, see below), `EMPTY_TRASH_DAYS` (WordPress's constant: 30 by default, 0 deletes posts and comments without the trash, and hs-admin and the REST API then offer only permanent deletes, as WordPress does; the wizard copies a literal number from `wp-config.php`), `UPLOAD_MAX_SIZE` (the upload limit, see below), `SMTP_HOST`, `SMTP_PORT`, `SMTP_TLS`, `SMTP_USER`, `SMTP_PASSWORD` and `MAIL_FROM` (the mail relay, see below)
- Login rate limits (docs/SECURITY_MODEL.md, "Login rate limits"): `LOGIN_LIMIT_ADDRESS` (default 5) wrong guesses from one client address within `LOGIN_LIMIT_WINDOW` seconds (default 900) refuse that address for the window, doubled for each refusal of the day before, up to a day; `LOGIN_LIMIT_ACCOUNT` (default 10) wrong guesses at one account in the window refuse it for the window, except from the last 8 addresses it logged in from since the start; one address checks one password at a time. The limits are whole numbers from 1 to 1000, the window from 1 to 86400; another value stops the start. Behind a proxy, set `BEHIND_PROXY=true`, or every client counts as the proxy's address
- Upload limit: `UPLOAD_MAX_SIZE`, 64 MB by default, takes the place of PHP's `upload_max_filesize` and `post_max_size`. It is a whole number of bytes, or one with a `K`, `M` or `G` suffix (either case) as `php.ini` writes it (`512K`, `64M`, `2G`), at least one byte; any other value stops the start. hs-admin prints it wherever WordPress prints `wp_max_upload_size()`: the media uploader and templates (Add New Media, the media library, the site icon on Settings > General), plupload's `max_file_size`, and Site Health's Info tab. The upload handler refuses larger files
- Mail (ADR 0016): `SMTP_HOST` names the relay every message goes to, over SMTP; unset, no mail is sent, each message is logged as not sent and the start log says mail is off. `SMTP_TLS` is `starttls` (the default: STARTTLS required, never a plain text fallback), `tls` (TLS from the first byte) or `none` (plain text, only to `localhost`, `127.0.0.1` or `::1`); `SMTP_PORT` defaults to 587, 465 or 25 by that mode. `SMTP_USER` and `SMTP_PASSWORD` log in with SMTP AUTH and are refused with `none`. The relay's certificate is checked against the host's certificate store and must match `SMTP_HOST`. `MAIL_FROM` is the sender address of every message, WordPress's default sender (`wordpress@` and the site's host without `www.`) when unset; a `From` header or plugin only sets the name shown. HyScribe's own limits: 3 password reset mails per account and 10 per client address in an hour, and 60 messages a minute in all, the rest waiting in a bounded queue. A send failure never fails the request; it is logged with the message's kind and the recipient's domain, never its subject, body or address
- Capability constants: the `wp-config.php` constants of the same names, which the setup wizard copies from a literal `define()`. Each takes `true`, `yes`, `on` or `1`, or `false`, `no`, `off` or `0`, in any case, as every yes or no key does (`BEHIND_PROXY`, `REST_PUBLIC_USERS`, `HTTP_OUTBOUND`); any other value stops the start with an error. A missing or empty key takes the safer value: `DISALLOW_UNFILTERED_HTML=true` (no one may post unfiltered HTML, where a default WordPress install lets administrators and editors), `ALLOW_UNFILTERED_UPLOADS=false` and `MULTISITE=false`. `MULTISITE=true` is refused at start, since multisite networks are not supported (M9). `./hyscribe setup` copies them; a value PHP computes is not copied, so the safer value holds until the owner sets it
- WP-Cron (ADR 0017): `DISABLE_WP_CRON` and `ALTERNATE_WP_CRON`, yes or no keys as the capability constants and copied the same way, both false by default. In primary mode the service runs the due events of the six core hooks HyScribe ports once a minute, behind PHP's `doing_cron` lock, unless `DISABLE_WP_CRON=true`; then `./hyscribe cron run` from the system's cron runs them. Cron is off in shadow mode, and when `object-cache.php` sits in the `wp-content` folder above `UPLOADS_DIR`. `ALTERNATE_WP_CRON` is ignored with a line in the log
- Image limits (ADR 0015): `IMAGE_MAX_BYTES` (64 MB), `IMAGE_MAX_WIDTH` and `IMAGE_MAX_HEIGHT` (32000 pixels), `IMAGE_MAX_AREA` (256000000 pixels) and `IMAGE_MAX_MEMORY` (1 GB), the PHP oracle's ImageMagick policy by default. Sizes in bytes take a `K`, `M` or `G` suffix as `php.ini` writes them; an image over a limit is kept with no sizes. Uploads are written to `UPLOADS_DIR`, or `uploads/` in the installation's folder for a new site, and served at `/wp-content/uploads/`
- Extension packages (ADR 0024): `hyscribe plugin install <file>` takes a package whose signature `<file>.minisig` verifies with a key of the hosted registry's key list kept in `registry/` (`keys.json` and `keys.json.<n>.minisig`, and `index.json` with `index.json.minisig` for revocations, copied there from the registry's `v1/` folder) or with a key in `EXTENSION_TRUSTED_KEYS`: minisign public keys an operator trusts for packages they build themselves, comma separated, read from `.env` or the environment by the command; a key that does not read refuses the install. Any other package installs only with `--unsigned`. The registry's root key, the project key `DC51D52E2C325EEB`, is compiled into the binary and signs the key list alone (a binary carrying more roots needs two of them)
- The hosted registry (ADR 0024): `EXTENSION_REGISTRY`, the registry's base URL, `https:` only (an `http:` URL stops the start); not set, it is the project's registry, `https://registry.hyscribe.org/`, and `off` turns the registry off. `hyscribe plugin install <name>[@<version>]` fetches the key list and index (kept verified in `registry/`, applying their revocations), the extension's version document and the newest compatible version's package (to `packages/.download-<id>-<version>`, removed after), checks its size, SHA-256 and signature, and installs it with `origin.txt` saying `registry`; `--downgrade` allows an older version, `--allow-new-grants` other grants or limits than the approved ones, `--replace-local` replacing a plugin installed from a local file. `hyscribe plugin update --check` lists the updates and revocations, `hyscribe plugin update <id>...` or `--all` installs them (same flags but `--replace-local`). These commands fetch from the registry's host only, whatever `HTTP_OUTBOUND` says, and send nothing about the site. With `EXTENSION_UPDATE_CHECK=on` (and `HTTP_OUTBOUND=on`) the service itself fetches the key list and index at its start and every 12 hours, applies their revocations and logs the updates, installing nothing; the Plugins screen shows the updates and revocations from the kept index
- Object cache (ADR 0026): `OBJECT_CACHE` (`on` or `off`; not set, on in primary mode and off in shadow mode), `OBJECT_CACHE_SIZE` (MiB, 64 by default) and `OBJECT_CACHE_TTL` (seconds, 60 by default). The service keeps the answers of database reads in memory, never the password hashes, session tokens or application passwords, and forgets them when HyScribe writes to their tables. Every HyScribe process of the installation (`hyscribe cron run`, `hyscribe plugin delete`) replaces `cache/object-cache.stamp` after a write, and the service empties its cache when it sees that. A write made by anything else (PHP WordPress, WP-CLI, SQL) shows within `OBJECT_CACHE_TTL`; `./hyscribe cache flush` makes it show at once. Set `OBJECT_CACHE=off` when another program writes to the database as a habit, or when several hosts serve one database. Site Health's Info tab shows the settings and how much it answers
- No config yet means the binary boots into setup mode, the browser wizard (see below)

## Service commands

```
./hyscribe setup                 the terminal setup wizard: writes .env
./hyscribe start                 run in the foreground (also the default with no arguments)
./hyscribe cache flush           empty the service's object and page caches after the database was changed by hand
./hyscribe service start         detach into the background (run/hyscribe.pid, logs/hyscribe.log)
./hyscribe service status        exit code 0 when running, 3 when not
./hyscribe service log [-n N] [-f]
./hyscribe service restart
./hyscribe service stop          SIGTERM, then SIGKILL after 15 seconds (on Windows, the stop and kill requests)
./hyscribe cron run              run the due cron events once (for DISABLE_WP_CRON sites)
./hyscribe install --if-missing  create a new site from the environment when the database has none
./hyscribe plugin install <file> check a local .hyx package and its signature, and unpack it into plugins/<slug>/ (--unsigned for a package no trusted key signed)
./hyscribe plugin delete <id>    remove plugins/<id>/ and its kept packages; refused while the plugin is active
```

- The running server holds an exclusive lock on `run/hyscribe.pid` (on Windows on `run/hyscribe.lock` beside it). Holding the lock is what "running" means, so a pid file left by a crash never blocks a start, and `stop` only signals the pid written by the lock holder. The server writes its pid when it takes the lock and a `listening` line once it accepts connections; until then `status` says `starting (pid N)`
- `setup`, `start`, `service start`, `service restart`, `plugin install` and `plugin delete` refuse to run as root
- `service start` reports `started` only once the server listens (the site, or the setup wizard in setup mode), waiting up to 30 seconds. If the server exits first, or does not listen in time (it is then stopped), it says so with the last log lines, which give the reason, and exits with 1
- `logs/hyscribe.log` is rotated at `service start` once it reaches 10 MiB, keeping `hyscribe.log.1` to `hyscribe.log.5`; `log -f` follows until the server stops
- `run/`, `logs/`, `sessions/`, `cache/`, `plugins/`, `packages/` and `registry/` and the folders in them are created with mode `0700`, the files in them with `0600`, whatever the umask; uploads take their folder's mode as PHP WordPress gives them (on Windows with the folder's permissions: see [Windows](#windows))

The service does not start at boot by itself. Add `@reboot /path/to/hyscribe service start` to the crontab, or use the container image with a restart policy. On macOS nothing is provided either; a launchd job is the system's way. On Windows a scheduled task does it.

## Setup modes

- **Browser wizard** (default, and the only option for non-interactive starts): the server boots into setup mode, gives a one-time access secret, and redirects every page to `/installation/step-1` until setup completes. The secret closes the window in which a stranger could claim a fresh install before the owner does; setup mode stops after 30 minutes without `.env`. Answers are held on the server, never in the browser. The secret is printed when a terminal runs the command; otherwise it is written to `logs/setup-secret` (mode `0600`), which setup mode deletes when it ends, whether by finishing, a stop or its timeout. It is never written to `logs/hyscribe.log`. Its security design is in [SETUP_WIZARD.md](SETUP_WIZARD.md).
- **Terminal wizard** (`./hyscribe setup`, for existing sites and new ones; see [SETUP_WIZARD.md](SETUP_WIZARD.md)): the same steps asked in the terminal, with the same live checks and hidden password input.
- **No wizard:** write `.env` by hand from `.env.example` before the first start.

Steps and the compatibility scan are described in [SETUP_WIZARD.md](SETUP_WIZARD.md).

## Behind a reverse proxy, or not

- Default: HyScribe serves plain HTTP on `127.0.0.1:8080`, so nothing is reachable from outside until you decide. Put nginx, Caddy or Traefik in front for TLS and set `BEHIND_PROXY=true` so forwarded headers are trusted. For the browser wizard on a remote server, use an SSH tunnel or start once with `BIND_HOST=0.0.0.0`
- Direct: binding to 80 and 443 needs root or `CAP_NET_BIND_SERVICE`; built-in TLS with ACME is a secondary goal
- The wizard asks "Running HyScribe behind a proxy?" and sets these keys

## Database changes on boot

Unlike products that run migrations on start, HyScribe never alters WordPress tables on start (ADR 0003). On boot it only checks `db_version` and creates `{prefix}hyscribe_*` tables if a feature needs them.

## Upgrades

1. Download the new archive and replace the binary; every other file in `hyscribe/` is kept
2. `./hyscribe service restart`

A built-in `hyscribe update` command is under consideration.

## Uninstall or switch back to PHP WordPress

`./hyscribe service stop`, then delete the `hyscribe/` folder (for a new site, move `uploads/` out first). The database and the original `wp-content` remain valid for PHP WordPress. Optionally drop the `{prefix}hyscribe_*` tables.
