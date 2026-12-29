# Running as a service

The binary runs itself in the background; no init script is needed to start it.

## Commands

Run them from the `hyscribe/` folder, as the user that owns it.

| Command | What it does |
| --- | --- |
| `./hyscribe service start` | Starts the server in the background, output to `logs/hyscribe.log`. Prints `started (pid N)` once it listens, or `already running (pid N)` |
| `./hyscribe service stop` | SIGTERM, then SIGKILL after 15 seconds. Prints `stopped (pid N)` |
| `./hyscribe service restart` | Stop, then start. Needed after any `.env` change |
| `./hyscribe service status` | `running (pid N)`, or `starting (pid N)` before it listens, and the last log line, exit code 0; `not running`, exit code 3 |
| `./hyscribe service log [-n N] [-f]` | The last N log lines (default 20); `-f` keeps following until the server stops |
| `./hyscribe start` | Runs the server in the foreground until SIGTERM or SIGINT. Also what the binary does with no command |
| `./hyscribe setup` | The terminal setup wizard, see [install.md](install.md) |
| `./hyscribe install [--if-missing]` | Creates a new site in an empty database from the environment and `.env`, with no browser, as a deploy command would; see [configuration.md](configuration.md). Needs `MODE=primary`, refuses root, never prints the administrator's password |
| `./hyscribe config check [--dir DIR]` | Checks the configuration without starting, see [configuration.md](configuration.md) |
| `./hyscribe cron run` | Runs the due events of WordPress's core scheduled jobs and of active extensions once and exits, for sites with `DISABLE_WP_CRON=true` (see [maintenance.md](maintenance.md)). Needs `.env` in primary mode, refuses root, and prints a line for each job it runs |
| `./hyscribe plugin install <file>` | Checks a local `.hyx` extension package and its signature `<file>.minisig` against the registry's key list kept in `registry/` or a key in `EXTENSION_TRUSTED_KEYS` ([configuration.md](configuration.md)), or neither with `--unsigned`, keeps it in `packages/` and unpacks it into `plugins/<id>/`; activate it from the Plugins screen. Given a name, `<name>[@<version>]`, it installs from the hosted registry at `EXTENSION_REGISTRY` (see [configuration.md](configuration.md)) |
| `./hyscribe plugin update --check \| <id>... \| --all` | Lists or installs the updates the hosted registry offers for extensions installed from it. New permissions and hooks are listed and withheld until decided; the plugin runs on without them |
| `./hyscribe plugin grants <id> [--approve <item>...] [--refuse <item>...] [--approve-all] [--refuse-optional]` | Lists an installed extension's permissions, each approved, refused or pending, or decides them, as the Permissions screen does (ADR 0032). Each hook an update added is listed as `hooks.added-action:<name>`, `hooks.added-filter:<name>` or `hooks.added-shortcode:<name>` and withheld until approved |
| `./hyscribe plugin delete <id> [--keep-data]` | Removes `plugins/<id>/` and its kept packages; refused while the extension is active. An extension of SDK 0.7 or later first runs its `uninstall`, which may delete its settings and tables; `--keep-data` skips that |
| `./hyscribe theme install <file>` | Checks a local `.hyx` theme package and its signature `<file>.minisig` as `plugin install` does, keeps it in `packages/themes/` and unpacks it into `themes/<id>/`; installing never activates, so activate it from the Themes screen. A theme is never fetched from the hosted registry and nothing is written to the database |
| `./hyscribe theme grants <id> [--approve <item>...] [--refuse <item>...] [--approve-all] [--refuse-optional]` | The same for an installed theme package. Its first activation on the Themes screen approves what it asks for; what an update adds waits |
| `./hyscribe theme delete <id>` | Removes `themes/<id>/` and its kept packages under `packages/themes/`; refused for the active theme and its parent (switch on the Themes screen first). Nothing of the database is written |
| `./hyscribe upgrade` | Upgrades a WordPress 7.0 or 7.1 database to 7.2's, as hs-admin's Database Update Required screen does; afterwards PHP WordPress must be 7.2 or later to serve the site (see [switching.md](switching.md)) |
| `./hyscribe cache flush` | Empties the running service's object cache and page cache after the database was changed by other means (see [configuration.md](configuration.md)) |
| `./hyscribe storage check \| push \| pull \| verify` | Tries the bucket's credentials, puts the uploads the bucket lacks, writes the bucket's files the uploads folder lacks, or compares both sides (see [storage.md](storage.md)) |
| `./hyscribe search-replace <old> <new> [--apply] [--tables <list>] [--skip-columns <list>] [--include-guid]` | Replaces an address in the core tables when a site moves, as `wp search-replace` does; only reports without `--apply` (see [maintenance.md](maintenance.md)) |
| `./hyscribe version` | Version, license and source location |
| `./hyscribe help [command]` | Help for every command |

Exit codes: 0 on success, 1 on an error (printed as `error: ...`), 2 for a command line it does not understand, 3 from `service status` when nothing runs.

## How it behaves

- "Running" means holding the lock on `run/hyscribe.pid`. A pid file left by a crash never blocks a start, and `stop` only signals the process that holds the lock
- `service start` returns once the server listens: it has connected to the database and opened its port (in setup mode, the wizard's port). It waits up to 30 seconds. If the server exits first, or does not listen in time, it prints the reason with the last log lines and exits with 1; a server that did not listen in time is stopped
- `service stop` also stops a server that is still starting
- Every command that writes or serves refuses to run as root
- Environment variables set when `service start` runs are passed on to the server, and override `.env`
- A server stopped by a signal logs `stopped on signal N` as its last line

## On Windows

The commands are the same, run as `.\hyscribe.exe` from the `hyscribe` folder. Windows has no signals, so:

- `service start` starts the server as a background process with no console window: closing the terminal does not stop it. It is not a Windows service
- The lock is held on `run\hyscribe.lock`, beside `run\hyscribe.pid`, since Windows refuses reads of a locked file; a stale pid file still never blocks a start
- `service stop` asks the server to stop through its named pipe (`\\.\pipe\hyscribe-<pid>`), which only the server's own user, administrators and the system can write to, and logs `stopped on signal 15` as SIGTERM would; after 15 seconds it tells the server to exit at once, as SIGKILL would. `service stop` prints `killed (pid N) after it ignored the stop request` then
- Ctrl-C at a foreground `hyscribe.exe start` stops it as SIGINT does (`stopped on signal 2`)
- Administrators are not refused, as Windows gives HyScribe no way to tell them without code outside its safe subset: run it from an ordinary account

## Starting at boot

HyScribe does not install itself into the init system. Either:

- add `@reboot /path/to/hyscribe/hyscribe service start` to the service user's crontab, or
- have a process supervisor run `/path/to/hyscribe/hyscribe start` in the foreground as the service user, with the `hyscribe/` folder as working directory, stopped with SIGTERM

On macOS the supervisor is launchd; HyScribe ships no launchd job yet. On Windows a scheduled task does it, for example, in PowerShell, `Register-ScheduledTask hyscribe -Trigger (New-ScheduledTaskTrigger -AtLogOn) -Action (New-ScheduledTaskAction -Execute "$HOME\hyscribe\hyscribe.exe" -Argument "service start" -WorkingDirectory "$HOME\hyscribe")`; HyScribe does not install itself as a Windows service.

## Behind a reverse proxy

- Keep `BIND_HOST=127.0.0.1` and point the proxy at `http://127.0.0.1:8080`
- Set `BEHIND_PROXY=true`, or every visitor counts as the proxy's address for login limits and comment flood checks. The proxy must append the client's address to `X-Forwarded-For`; HyScribe reads every `X-Forwarded-For` line in order as one list and takes its last entry, the one the proxy appended, but only from a peer listed in `TRUSTED_PROXIES` (default `127.0.0.1,::1`); list the proxy's address there if it connects from another machine, or `private` if its address on a private network changes ([configuration.md](configuration.md))
- This assumes HyScribe is reachable only through one proxy, which appends exactly one entry, either to the client's header (nginx's `$proxy_add_x_forwarded_for`, Apache's `mod_proxy`, Caddy, Traefik) or as a separate line (HAProxy's `option forwardfor`). Behind a chain of proxies or a CDN in front of the proxy, make the last proxy replace the header with the address it trusts, or the last entry names the CDN rather than the client
- The entry may be `ip`, `ip:port`, `[ipv6]` or `[ipv6]:port`. An entry that names no address, such as `unknown`, refuses that request's login guesses and logs `login refused: the proxy's last X-Forwarded-For entry ... names no address`; fix the proxy's format if you see it
- Terminate HTTPS at the proxy. HyScribe treats the site as HTTPS when its `siteurl` (or `WP_SITEURL`) starts with `https:`, and then marks login cookies secure
- HyScribe serves `/wp-content/uploads/` itself, from `UPLOADS_DIR` or `hyscribe/uploads/`. A proxy may serve that folder directly instead, if it keeps HyScribe's headers: `nosniff`, and files other than images, audio, video, PDF and text sent as downloads (see [security.md](security.md))
- A CDN in front may keep visitors' pages when `CDN_CACHE_TTL` is set; see [replicas.md](replicas.md) for what it is told and how to keep logged in users past it
- `/wp-login.php` and `/wp-admin/...` answer `307` redirects to `/hs-login` and `/hs-admin/...`, keeping the query, so old links and bookmarks work

## Logs

- Everything the server prints goes to `logs/hyscribe.log`, mode `0600`, in a `0700` folder
- At each `service start`, a log of 10 MiB or more is rotated to `hyscribe.log.1`, keeping `.1` to `.5`
- `./hyscribe start` in the foreground prints to the terminal instead

What it logs:

- At start: the version, pid, mode and address, then `outbound fetches off`, `outbound fetches on` or `outbound fetches on over HTTP only: no certificate store was found`
- `writes refused: ...` at start in primary mode, for each table or `db_version` HyScribe will not write to
- `cron: ...` at start when the scheduled jobs do not run in the service (shadow mode, `DISABLE_WP_CRON`, an `object-cache.php`) or `ALTERNATE_WP_CRON` is set, and later for each run that does something, waits for PHP's lock or fails
- In setup mode: the setup address and where the one-time secret is, `logs/setup-secret`, never the secret itself. That file is mode `0600` and deleted when setup mode ends. `service start` always writes that file, and at a terminal also prints the secret; `./hyscribe start` at a terminal prints it to the terminal and writes no file
- `database error: ...` when a query fails; visitors see an error page without the details
- `stopped on signal N` at the end

It does not log requests. Use the reverse proxy's access log for those. Passwords, keys, salts, nonces and cookies are never logged.
