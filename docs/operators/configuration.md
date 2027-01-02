# Configuration

HyScribe reads its settings from `.env` in the `hyscribe/` folder, next to the binary. The setup wizard writes it; `.env.example` in the archive lists every key with a comment.

## Rules

- One `KEY=value` per line; `#` starts a comment. Values may be double quoted, as the wizard writes them
- `.env` must be readable by its owner only (`chmod 600 .env`). Any group or other permission bit stops the start
- With `PAGE_CACHE` on, `cache/` and `cache/pages/` belong to the service alone: HyScribe creates them with mode 0700, and a folder it cannot set to 0700 (one owned by another user, made ahead of time or mounted) stops the start with `cannot open the page cache in cache/pages`. Let HyScribe create the folder, or give it to the user the service runs as
- Real environment variables override `.env`, key by key, so a container or a supervisor can inject a setting
- `HYSCRIBE_HOME`, from the environment only, names another folder as the installation's, where `.env`, `logs/` and the rest live instead of the binary's folder: an absolute path to an existing folder, or the start stops with an error. The container image sets it to `/hyscribe` ([docker.md](docker.md))
- No `.env`, and neither `DB_NAME` nor `DATABASE_URL` in the environment, means the site is not set up: the binary starts the setup wizard instead of the site
- A key set to an empty value counts as not set
- Every yes or no key (`BEHIND_PROXY`, `REST_PUBLIC_USERS`, `AUTHOR_ARCHIVES`, `USER_SWITCHING`, `HTTP_OUTBOUND`, `EXTENSION_UPDATE_CHECK`, `EXTENSION_BROWSER_INSTALL` and the WordPress constants below) takes `true`, `yes`, `on` or `1`, and `false`, `no`, `off` or `0`, in any case
- A value that cannot be used (a port of 0, `MODE=read`, `BEHIND_PROXY=maybe`) stops the start with an error naming the key. Secret values are never printed
- Settings are read once at start. After editing `.env`, run `./hyscribe service restart`

Check a configuration without starting anything:

```
./hyscribe config check                  the .env next to the binary
./hyscribe config check --dir /path      the .env in another folder
```

It prints a summary with no passwords, keys or salts, or the first problem it finds, and exits with 1 on a problem.

## Every key

The default is what HyScribe uses when the key is missing or empty. A test in `crates/hyscribe-config` fails when a key the loader reads is missing from this table, when the table names a key the loader does not read, or when a default here differs from the loader's.

### Database

| Key | Default | What it does |
| --- | --- | --- |
| `DATABASE_URL` | not set | For platforms that inject the database as one URL, `mysql://user:password@host:port/database` (the scheme may also be `mariadb`), optionally with `?ssl-mode=required` (`preferred`, `required`, `verify-ca` or `verify-identity`, in any case, with `_` or `-`). It fills `DB_HOST`, `DB_PORT`, `DB_NAME`, `DB_USER`, `DB_PASSWORD` and `DB_SSL_MODE`, but only the ones nothing else sets: an explicit `DB_*` key, in the environment or in `.env`, wins over it. The user and the password are percent decoded (`%40` is `@`). It is read from the process environment only, never from `.env`, and is never printed or logged: an error names `DATABASE_URL` and says what is wrong, never the value. Other query parameters are ignored. An unknown scheme stops the start |
| `DB_HOST` | `localhost` | Database server, as `DB_HOST` in `wp-config.php`. A Unix socket is written `localhost:/run/mysqld/mysqld.sock`; only `localhost` takes a socket, as for PHP's `mysqli` |
| `DB_PORT` | `3306` | Database port, 1 to 65535. Not used with a socket |
| `DB_NAME` | required | Database name |
| `DB_USER` | required | Database user. In primary mode it needs the rights PHP WordPress's user has |
| `DB_PASSWORD` | not set | Its password |
| `DB_PREFIX` | `wp_` | `$table_prefix` from `wp-config.php`. Letters, digits and underscores only |
| `DB_CHARSET` | `utf8mb4` | Connection character set. The wizard turns `utf8` from `wp-config.php` into `utf8mb4`, as WordPress does |
| `DB_READ_USER` | not set | Optional user granted only `SELECT`. When set, every read and all of shadow mode use it, so a fault in a read cannot write. Without it, reads use `DB_USER` on a read only session |
| `DB_READ_PASSWORD` | not set | Its password. Setting it without `DB_READ_USER` stops the start |
| `DB_EXTENSION_USERS` | `off` | An opt-in: a database account for each active extension with a `[database]` grant, granted its tables alone, which runs its statements outside actions, so the server refuses a table or column the SQL checker should have refused (ADR 0025). `auto` makes them where `DB_USER` holds `CREATE USER` and may grant `SELECT`, `INSERT`, `UPDATE` and `DELETE` on the database (`WITH GRANT OPTION`) and a probe account it makes can log in (on MySQL 8, whose `caching_sha2_password` sends a new account's password over TLS only, that needs the server to offer TLS, below), else the start log says the checker alone guards; `on` stops the start without them, shadow mode included; `off`, the default, makes none, and the SQL checker with the manifest's grants is then the limit of an extension's statements. The accounts are named `hsx_` and 20 hex digits, at `DB_USER`'s host; their passwords are random, held in memory only and new at every start and activation; deactivation and `hyscribe plugin delete` drop them. Accounts an earlier `auto` made stay when it is `off`: the start log names how many remain, and `hyscribe plugin delete` or `DROP USER` removes each |
| `DB_SSL_MODE` | `preferred` | TLS to the database, as MySQL's client names the modes: `preferred` encrypts when the server offers TLS and connects plainly otherwise, `required` refuses a plain connection, `verify-ca` also checks the server's certificate against `DB_SSL_CA` (or the public authorities without it), `verify-identity` also checks it was issued for `DB_HOST`. Only the two verify modes stop a man in the middle |
| `DB_SSL_CA` | not set | A PEM file of the authorities the server's certificate is checked against. Alone it means `verify-ca`; with `preferred` or `required` it stops the start, as it would check nothing |

HyScribe uses TLS to the database server when the server offers it (`DB_SSL_MODE`, above): MySQL 8.4's default `caching_sha2_password` sends the password over TLS only.

### Network

| Key | Default | What it does |
| --- | --- | --- |
| `BIND_HOST` | `127.0.0.1` | IP address to listen on. The default keeps the site private until a proxy is in front. `0.0.0.0` listens on every IPv4 address; `::` listens on every IPv6 address and takes IPv4 connections too, wherever the system allows it, which a platform whose health probe reaches the site over IPv6 needs. A host name is refused |
| `PORT` | `8080` | Port to listen on, 1 to 65535, from the environment or `.env` (a platform that injects `PORT` needs nothing else). Ports below 1024 need `CAP_NET_BIND_SERVICE`, and HyScribe refuses to run as root |
| `BEHIND_PROXY` | `false` | `true` when a reverse proxy is in front: the last `X-Forwarded-For` address then names the client for login limits, comment flood checks, mail limits, the registration cap and a comment's stored address, when the connection comes from a peer in `TRUSTED_PROXIES` |
| `TRUSTED_PROXIES` | `127.0.0.1,::1` | With `BEHIND_PROXY` on, the peers `X-Forwarded-For` is believed from: up to 256 comma separated IP addresses or CIDR ranges, such as `10.0.0.0/8` or `fd00::/8`, or `private`. A connection from any other peer counts as its own address, whatever header it sends, so a client that reaches the port directly cannot name its address. `private` stands for every loopback and private peer, for a platform whose proxy has no fixed address: `127.0.0.0/8`, `::1`, `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `100.64.0.0/10` and `fc00::/7`, also in their IPv4-mapped IPv6 form, but not link-local addresses (ADR 0031). Anything on that network then names its own client, so the port must be reachable only through the proxy; the start log warns of it. An invalid entry stops the start |
| `REQUEST_TIME_LIMIT` | `30` | Seconds a request may run, from 1 to 86400. A request still running past it answers 503 and its unfinished write rolls back, so a write is never left half done. The database server stops each read of a request at the same limit, which answers as a database error. Cron, the mail queue, exports, upgrades and the command line run outside requests and are not cut by it |
| `PAGE_CACHE` | `off` | On when unset in primary mode, off when unset in shadow mode, where PHP WordPress writes. Keeps visitors' pages in `cache/pages/` and serves them again without the database (ADR 0027). Logged in users, commenters, previews and anything but a plain page, posts feed or sitemap are always rendered; a search is kept only as the first page of results, for a term asked twice within a minute, in a twentieth of the cache. Every write HyScribe makes empties it; run `hyscribe cache flush` after changing the database by other means |
| `PAGE_CACHE_TTL` | `600` | Seconds a cached page is served, from 1 to 86400; the bound on how long a write made outside HyScribe stays unseen |
| `PAGE_CACHE_MAX_SIZE` | `256M` | The most the cached pages take on disk, in bytes or with a K, M or G suffix; past it the least recently used are removed |
| `CDN_CACHE_TTL` | not set | Seconds a CDN or another shared cache in front may keep a page, from 1 to 31536000. Set, exactly the answers the page cache would keep (a visitor's plain page, posts feed or sitemap, a 200 that sets no cookie, to a request with no login, post password, settings or commenter cookie) carry `Cache-Control: public, max-age=0, s-maxage=N` and `CDN-Cache-Control: max-age=N`, with `PAGE_CACHE` on or off; every other answer is left as it is. HyScribe never purges the CDN, so N is how long a change can take to show there. Unset, no answer tells a shared cache it may keep it. See [replicas.md](replicas.md) |

### Site

| Key | Default | What it does |
| --- | --- | --- |
| `MODE` | `shadow` | `shadow` serves the site read only and never writes. `primary` serves and writes. Logins and hs-admin work in primary mode only |
| `WP_HOME` | not set | Overrides the `home` option, as the constant in `wp-config.php` does. Useful to try a copy of a site on another address |
| `WP_SITEURL` | not set | Overrides the `siteurl` option, as the constant does. An `https:` address marks login cookies secure |
| `UPLOADS_DIR` | not set | An existing site's uploads folder, left where it is. Uploads are written there and served at `/wp-content/uploads/`; without it, in `uploads/` in the installation's folder |
| `REST_PUBLIC_USERS` | `on` | `on` answers visitors at `/wp-json/wp/v2/users` as WordPress does, listing every user with published posts. `off` answers visitors as a site where no user has published posts |
| `AUTHOR_ARCHIVES` | `off` | `on` serves author archives (`?author=N`, `?author_name=`, `/author/<nicename>/`, their pages and feeds) as WordPress does, and redirects `?author=N` to `/author/<nicename>/` under pretty permalinks. This reveals each author's nicename, which WordPress derives from the login name, to anyone who counts up the IDs, which is why it is off by default ([security.md](security.md)). `off` answers all of them 404, so the author links themes print lead to a 404 |
| `USER_SWITCHING` | `off` | `on` adds "Switch To" to the Users list and Edit User: a person who may edit the user, and who holds every capability the user holds, acts as them and switches back from the toolbar or the notice on every hs-admin screen. The user's password, email address, sessions and personal data exports stay closed to them, and each switch, return and refusal is in `logs/hyscribe.log` ([security.md](security.md)). `off` offers nothing and ends the switches in progress. Primary mode only |
| `HTTP_OUTBOUND` | `off` | `on` lets the server fetch from other sites, to public addresses only (see [security.md](security.md)). `off` makes no outbound request at all |
| `EMBED_ALLOWED_HOSTS` | `providers` | Where embeds may fetch from. `providers` (also unset or empty): WordPress's oEmbed providers only. `providers,media.example.org`: the providers and these hosts, whose pages are also searched for an oEmbed link. Host names alone (no `providers`): only those hosts. `none`: no embed fetches. Names are comma separated, without scheme, port or path, matched exactly. A URL outside the list stays a plain link, nothing is fetched and no `_oembed_` row is written. Fetching also needs `HTTP_OUTBOUND=on` |
| `EXTENSION_TRUSTED_KEYS` | not set | minisign public keys trusted for extension packages you build yourself, comma separated: `hyscribe plugin install <file>` takes a package whose signature `<file>.minisig` one of them made. A key that does not read refuses the install. These keys never stand in for the hosted registry. The packages of the [HyScribe-Extensions releases](https://github.com/hyscaler/HyScribe-Extensions/releases/tag/v0.2.4) are signed with the project key `RWTrXjIsLtVR3IjvT4CDGQdkw7q3rJP8pnyHMwEDjJUhWQgsuqjLY5v3` (key id `DC51D52E2C325EEB`); add it here to install them |
| `EXTENSION_REGISTRY` | `https://registry.hyscribe.org/` | The hosted registry's base URL, `https:` only (an `http:` URL stops the start): a mirror or a registry of your own. `hyscribe plugin install <name>` and `hyscribe plugin update` fetch from it whatever `HTTP_OUTBOUND` says; what they install is still checked against the root keys compiled into the binary, so a mirror can withhold files but forge none. Not set, it is the project's registry, `https://registry.hyscribe.org/`; `off` turns the registry off, and the commands say so. Give the base URL: a trailing `v1/` is dropped |
| `EXTENSION_UPDATE_CHECK` | `off` | `on` makes the service fetch the registry's key list and index at its start and every 12 hours, verify them against the root keys compiled into the binary, keep them in `registry/` and stop any installed extension the registry has revoked. It installs nothing: the Plugins screen shows the updates, and `hyscribe plugin update <id>` installs them. Nothing about the site is sent. Needs `HTTP_OUTBOUND=on` and `EXTENSION_REGISTRY`; without either the start log says the check is off |
| `EXTENSION_BROWSER_INSTALL` | `off` | `on` lets administrators, and no other role, install extension plugins from hs-admin: Add Plugin lists and searches the registry's plugins in the kept index (the search box lists as you type) and installs one by name (also needs `HTTP_OUTBOUND=on` and `EXTENSION_REGISTRY`; when no index is kept yet, opening Add Plugins fetches it, as `hyscribe plugin update --check` does, so `EXTENSION_UPDATE_CHECK` is not needed for the list, only to keep it fresh), and Upload Plugin takes a `.hyx` package with its `.minisig` signature. A package installs only when it verifies as `hyscribe plugin install` verifies it, against the registry's key list kept in `registry/` or a key in `EXTENSION_TRUSTED_KEYS`, never unsigned; a registry key's signature is checked against the key list fetched again first, or, when it cannot be fetched, one fetched in the last 24 hours, never one copied in by hand; the screen shows what it asks for, and it installs once the administrator confirms with their password. A package of an installed plugin replaces it when it has a later version and the same signer (the registry, or the same trusted key) and asks for no required permission still to approve; the page compares the two first and takes the password. A theme installed from a package is updated the same way, from Update Theme on the Themes screen. Downgrades, unsigned packages and new themes stay on the server. The Plugins screen also shows Delete for an inactive extension (its row, and the bulk action): the confirmation page, as PHP's, names what goes, runs its `uninstall` as `hyscribe plugin delete` does, and deletes it once the administrator confirms with their password; an active plugin is never deleted. An installed plugin runs only once activated from the Plugins screen. `off`: files never change from the browser. Read at start only, never settable from the browser |
| `RSS_ALLOWED_HOSTS` | not set | The hosts the RSS block may fetch feeds from, comma separated host names (no scheme, port or path), matched exactly. Empty: every RSS block shows WordPress's error for a feed it cannot reach. Fetching also needs `HTTP_OUTBOUND=on` |
| `UPLOAD_MAX_SIZE` | `64M` | The largest upload, in place of PHP's `upload_max_filesize` and `post_max_size`: whole bytes, or a number with `K`, `M` or `G` (either case), at least one byte. hs-admin shows it where WordPress shows its upload limit. It is for files: the fields of a form, and JSON sent where files are uploaded, may come to 8 MiB, PHP's default `post_max_size`, and any other form or JSON body to 2 MiB |
| `IMAGE_MAX_BYTES` | `64M` | The largest image whose sizes are made, as a size like `UPLOAD_MAX_SIZE`. A larger image is kept with no sizes |
| `IMAGE_MAX_WIDTH` | `32000` | The widest image whose sizes are made, in pixels, from 1 to 4294967295 |
| `IMAGE_MAX_HEIGHT` | `32000` | The tallest image whose sizes are made, in pixels, from 1 to 4294967295 |
| `IMAGE_MAX_AREA` | `256000000` | The most pixels an image whose sizes are made may have |
| `IMAGE_MAX_MEMORY` | `1G` | The most memory decoding one image may take, as a size. A job counts 36 working bytes a pixel on top of the source's depth (4 for a JPEG, GIF or WebP, 8 for a PNG), so the default 1G makes sizes up to about 26 megapixels, about 53 at 2G, and about 24 and 48 for a PNG. The defaults are the PHP oracle's ImageMagick policy. A picture over any of these limits is kept with no sizes and the log says which limit stopped it, its value and, for the memory, the value that would have been enough |

### Object cache

HyScribe keeps the answers of database reads in memory and forgets them when it writes to their tables (ADR 0026). A write made by another program shows within `OBJECT_CACHE_TTL`; run `./hyscribe cache flush` after changing the database with WP-CLI or SQL, and set `OBJECT_CACHE=off` where another program writes to it as a habit.

| Key | Default | What it does |
| --- | --- | --- |
| `OBJECT_CACHE` | not set | `on` or `off`. Not set, it is on in primary mode and off in shadow mode, where PHP WordPress writes |
| `OBJECT_CACHE_SIZE` | `64` | The most memory it holds, in MiB, from 1 to 65536 |
| `OBJECT_CACHE_TTL` | `60` | How long an answer is used, in seconds, from 1 to 86400: the longest a write made outside HyScribe can go unseen |

Several HyScribe services on one database, each with its own `hyscribe/` folder (replicas of a container), do not hear of each other's writes: a write through one replica leaves the others' object caches as they were until `OBJECT_CACHE_TTL` passes. Run every replica with `OBJECT_CACHE=off`, or accept that bound ([replicas.md](replicas.md)).

### WordPress constants

The wizard copies these from `wp-config.php` when they are literal values there. A missing key takes the safer value, which for `DISALLOW_UNFILTERED_HTML` differs from a default WordPress install.

| Key | Default | What it does |
| --- | --- | --- |
| `DISALLOW_UNFILTERED_HTML` | `true` | No one, administrators included, may save unfiltered HTML. Set `false` for WordPress's own behaviour |
| `ALLOW_UNFILTERED_UPLOADS` | `false` | As the WordPress constant |
| `MULTISITE` | `false` | `true` stops the start: multisite networks are not supported |
| `EMPTY_TRASH_DAYS` | `30` | Days posts and comments stay in the trash. `0` deletes them at once, and hs-admin and the REST API then offer only permanent deletes, as WordPress does |
| `MEDIA_TRASH` | `false` | Whether media files go to the trash before they are deleted, as `wp-config.php`'s constant of the same name. hs-admin's Media screens, the edit screens and the General settings answer 501 while it is `true` |
| `DISABLE_WP_CRON` | `false` | `true` stops the service's once a minute run of WordPress's scheduled core jobs (publishing scheduled posts, emptying the trash, deleting expired transients and old auto-drafts and exports, failing stale privacy requests). Run `./hyscribe cron run` from the system's cron or another scheduler instead ([replicas.md](replicas.md)). Same values as above |
| `ALTERNATE_WP_CRON` | `false` | Accepted and ignored, with a line in the log: HyScribe makes no loopback request to replace. Same values |

A plugin's own constants, such as `WC_REMOVE_ALL_DATA=true`, go in the site's `.env` file under their names, as `define()` would set them in `wp-config.php`; the process environment is never read for them, as it holds the platform's own variables. An extension reads one only when its manifest lists it under `[constants] read` ([../EXTENSIONS.md](../EXTENSIONS.md)): `true` and `false` arrive as booleans, an integer as a number, anything else as text, and an empty value (`NAME=`) as a defined empty string, as `define('NAME', '')` does. A constant that holds a secret or the address of a service is never given to an extension, and a manifest listing one is refused: the keys and salts, the settings HyScribe reads for the database, the object cache, the object store, mail and the registry, any name with `PASS`, `SECRET`, `TOKEN`, `PRIVATE`, `CREDENTIAL`, `AUTH`, `DATABASE`, `DSN` or `ACCESS_KEY` in it or ending in `_KEY`, `_KEYS` or `_SALT`, any name starting with `DB_`, `SMTP_` or `HYSCRIBE_`, and any constant whose value carries a login (`scheme://user:password@host`, or `user:password@host`, the password holding any character), or holds an `@` after a scheme, whatever its name.

### Storage

Where uploads are kept ([storage.md](storage.md)). The defaults keep them in the uploads folder.

| Key | Default | What it does |
| --- | --- | --- |
| `STORAGE` | `local` | `local`, `s3` or `azure` |
| `STORAGE_BUCKET` | not set | The bucket, for Azure the container. Required with `s3` or `azure` |
| `STORAGE_PREFIX` | `uploads` | The key prefix of uploads |
| `STORAGE_REGION` | not set | The region. Required with `s3`, not used with `azure` |
| `STORAGE_ENDPOINT` | not set | The store's address. Empty for AWS and Azure |
| `STORAGE_PATH_STYLE` | `no` | Address the bucket in the path. Turned on by `STORAGE_ENDPOINT` unless set, except with `STORAGE=azure` |
| `STORAGE_CONDITIONAL_PUT` | `yes` | Send `If-None-Match: *` with each new object on S3. `no` checks with `HEAD` under an in-process lock instead, for stores such as Backblaze B2 that answer 501; only one instance, and no `storage push` beside it, may write to the bucket. Refused with `STORAGE=azure` |
| `STORAGE_CREDENTIALS` | `keys` | `keys`, or `instance` for the host's role |
| `STORAGE_ACCESS_KEY_ID` | not set | The access key id, for Azure the storage account's name |
| `STORAGE_SECRET_ACCESS_KEY` | not set | The secret, for Azure the account key |
| `STORAGE_SESSION_TOKEN` | not set | The token of temporary keys, for Azure a shared access signature |
| `STORAGE_PUBLIC_URL` | not set | Where visitors fetch uploads from. Empty: HyScribe serves them |
| `STORAGE_ACL` | `none` | A canned ACL put with each object |
| `STORAGE_CACHE_CONTROL` | `public, max-age=31536000, immutable` | The `Cache-Control` put with each object |
| `STORAGE_ALLOW_PRIVATE_ENDPOINT` | `no` | Allow plain `http://` to `localhost` or a private address |

### Login limits

HyScribe's own; PHP WordPress has none. Details in [security.md](security.md).

| Key | Default | What it does |
| --- | --- | --- |
| `LOGIN_LIMIT_ADDRESS` | `5` | Wrong passwords from one client address within the window before that address is refused. 1 to 1000 |
| `LOGIN_LIMIT_ACCOUNT` | `10` | Wrong passwords at one account within the window before it is refused, except from its recent login addresses. 1 to 1000 |
| `LOGIN_LIMIT_WINDOW` | `900` | The window, in seconds. 1 to 86400 |
| `REGISTRATION_LIMIT_ADDRESS` | `3` | Accounts one client address may create in an hour, by registration and in a form of an extension such as a shop's checkout, 0 to 1000. Past it, registration answers WordPress's own registration error and writes nothing. Raise it where many people share one address, such as an office or a school. Site Health shows it. `-1` turns the cap off. Only accounts really created count |

### Mail

HyScribe sends mail to an SMTP relay you name, never through a local `sendmail` (ADR 0016). Without `SMTP_HOST` no mail is sent: each message is logged as not sent, the start log says mail is off, and users cannot reset their own passwords, as on a PHP host whose mail is broken. The relay's certificate must match `SMTP_HOST` and is checked against the host's certificate store; there is no setting to skip the check.

| Key | Default | What it does |
| --- | --- | --- |
| `SMTP_HOST` | not set | The relay's host name or IP address. Unset sends no mail |
| `SMTP_PORT` | not set | The relay's port: 587 for `starttls`, 465 for `tls` and 25 for `none` when unset |
| `SMTP_TLS` | `starttls` | `starttls` requires STARTTLS (a relay that does not offer it fails the send, never falling back to plain text), `tls` speaks TLS from the first byte, `none` is plain text and only for a relay on this machine (`localhost`, `127.0.0.1` or `::1`) |
| `SMTP_USER` | not set | The login for SMTP AUTH; unset logs in as no one. Refused with `SMTP_TLS=none`, so credentials never travel unencrypted |
| `SMTP_PASSWORD` | not set | Its password. Never logged |
| `MAIL_FROM` | not set | The sender address of every message, one plain address such as `wordpress@example.com`. Unset uses WordPress's default sender, `wordpress@` and the site's host without `www.`. A plugin or a message's `From` header changes only the name shown |

Limits (HyScribe's own; PHP WordPress has none): at most 3 password reset mails per account and 10 per client address (an IPv6 address by its /64) in an hour, refused past that as a failed send; at most 60 messages a minute in all, the rest waiting in a queue of 1,000 that refuses only when full. A password reset waits up to 30 seconds for its mail and leaves before the queued ones; other messages, a plugin's too, are sent in the background, and one still queued when the service stops is lost. Each message is logged on one line with its kind, the recipient's domain, the outcome, the relay's reply code and the time taken, never its subject, body or full address.

#### One click unsubscribe

A plugin that sends a newsletter can give each message the headers `List-Unsubscribe` and `List-Unsubscribe-Post`, from which mail apps show their own unsubscribe button. HyScribe passes them to the relay and does not sign mail itself, so the relay has to:

- Sign each message with DKIM, and list both `List-Unsubscribe` and `List-Unsubscribe-Post` in the signature's `h=` tag. RFC 8058 has mail apps ignore one click unsubscribe without a valid signature over both
- Sign with a key of the domain of `MAIL_FROM`, so that the signature also counts for DMARC
- Leave both headers as they are. A relay that adds its own `List-Unsubscribe` or rewrites links must do so before it signs

To check, send yourself a message and read its source: the `DKIM-Signature` header's `h=` names both headers, and `Authentication-Results` says `dkim=pass`. The headers RFC 6376 recommends signing, which a signer may take as its default, include `List-Unsubscribe` but not the newer `List-Unsubscribe-Post`: look at `SignHeaders` in OpenDKIM or `sign_headers` in Rspamd. A hosted relay's documentation says which headers it signs.

### New site from the environment

`hyscribe install` creates a new site with no browser, from these keys and `WP_HOME` (the site's address, above), for a deploy command that runs before traffic. The keys are read as the others are, from the environment and `.env`. The password is required, since a made one would have to be printed into a log, and is never printed.

| Key | Default | What it does |
| --- | --- | --- |
| `INSTALL_SITE_TITLE` | not set | The site's title. Empty is allowed, as in WordPress's install screen |
| `INSTALL_ADMIN_USER` | not set | The first administrator's login. Required by `hyscribe install`; checked as WordPress's install screen checks it |
| `INSTALL_ADMIN_EMAIL` | not set | Its email address, also the site's. Required by `hyscribe install` |
| `INSTALL_ADMIN_PASSWORD` | not set | Its password. Required by `hyscribe install`; put it in the platform's secrets, never in a file that is committed |
| `INSTALL_SITE_PUBLIC` | `true` | `false` asks search engines not to index the site (`blog_public`). Same values as the other yes or no keys |

```
./hyscribe install                 create the site; an existing install is an error
./hyscribe install --if-missing    do nothing, and exit 0, when the database already holds an install
```

The command writes the tables and rows the setup wizard writes, which are the ones PHP's `wp_install()` leaves, and nothing else: no `.env` and no files. It needs `MODE=primary` and a database with no table of the `DB_PREFIX`. With `--if-missing`, a database that has the prefix's `options` table is left alone and the command exits 0, so it can run on every deploy; a database with some of the prefix's tables but no `options` table is an error, never skipped. A failed install drops the tables it made. It prints a line saying what it did, never a password. The command makes no keys or salts: when any of the eight of the section below is not set, it stops with an error naming the missing keys, never their values, before it touches the database. Set the same eight in the environment of every instance, so replicas agree and none is generated into a deploy log.

### Keys and salts

The eight keys and salts of `wp-config.php`, and `SECRET_KEY` and `SECRET_SALT` where it defines them. Copy them from the existing site so its users' logins keep working; the wizard copies them, and generates any of the eight it cannot copy. A key that is not set falls back to the one stored in the database options (`auth_key` and so on), as WordPress does; with neither, logins fail.

| Key | Default | What it does |
| --- | --- | --- |
| `AUTH_KEY` | not set | As in `wp-config.php` |
| `SECURE_AUTH_KEY` | not set | As in `wp-config.php` |
| `LOGGED_IN_KEY` | not set | As in `wp-config.php` |
| `NONCE_KEY` | not set | As in `wp-config.php` |
| `AUTH_SALT` | not set | As in `wp-config.php` |
| `SECURE_AUTH_SALT` | not set | As in `wp-config.php` |
| `LOGGED_IN_SALT` | not set | As in `wp-config.php` |
| `NONCE_SALT` | not set | As in `wp-config.php` |
| `SECRET_KEY` | not set | As in `wp-config.php`, only where it defines it: the fallback for each `_KEY` above that is unusable, and the key plugins sign their own hashes with (a Contact Form 7 submission, for instance) before the `secret_key` option |
| `SECRET_SALT` | not set | As in `wp-config.php`, only where it defines it: the fallback for `AUTH_SALT` |

## Not configurable yet

- The request line limit (8,191 bytes, as Apache) and the 30 second header timeout
- The 60 seconds a client may take nothing of an answer before its connection is closed
- The 1,024 connections at once, and the 128 of them one public address may hold (an IPv6 client by its /64); loopback and private addresses, and the proxies of `TRUSTED_PROXIES` under `BEHIND_PROXY`, are not counted, so a reverse proxy or a container's port forwarding is never held to it
- The database connections the service reads with: twice the CPUs, from 8 to 32, opened as requests need them, beside the writer's 8 and 2 for reads that run past a request
- Log rotation size and count
