# 0029: Object storage for uploads

- Status: Accepted (2026-12-14)
- Date: 2026-12-14

## Context

A site's media lives in the uploads folder, so HyScribe cannot run on stateless or autoscaled hosts, several instances behind a load balancer do not see the same files, and every image is served by the HyScribe process. Operators of PHP WordPress solve this with an offload plugin that keeps the media in an object store. HyScribe has to offer the same, and the switch back to PHP WordPress (ADR 0003) has to keep working: the database a HyScribe site leaves behind must be the one PHP WordPress reads with a common offload plugin installed.

Two plugins define what an offloaded site looks like. WP Offload Media (GPL) keeps its own `{prefix}as3cf_items` table and settings in options. Human Made's S3 Uploads (GPL-2.0-or-later, `composer.json` `GPL-2.0+`, read at version 3.0.11) changes nothing in the database.

## What S3 Uploads does

Read from the plugin's source (`s3-uploads.php`, `inc/namespace.php`, `inc/class-plugin.php`):

- Constants in `wp-config.php`: `S3_UPLOADS_BUCKET` (required, may carry a path: `bucket/path`), `S3_UPLOADS_REGION` (required), `S3_UPLOADS_KEY` and `S3_UPLOADS_SECRET` (both, or `S3_UPLOADS_USE_INSTANCE_PROFILE` for the instance role), `S3_UPLOADS_BUCKET_URL` (the public base URL), `S3_UPLOADS_OBJECT_ACL` (default `public-read`), `S3_UPLOADS_AUTOENABLE` (false turns the URL rewriting off unless the option `s3_uploads_enabled` is `enabled`), `S3_UPLOADS_DISABLE_REPLACE_UPLOAD_URL` and `S3_UPLOADS_USE_LOCAL` (development)
- The `upload_dir` filter replaces `WP_CONTENT_DIR` in `path` and `basedir` with `s3://<bucket>`, so a file lands at the key `<bucket path>/uploads/<year>/<month>/<name>`, and sets `url` and `baseurl` to the bucket URL followed by `/uploads...`. The bucket URL is `S3_UPLOADS_BUCKET_URL`, else `https://<bucket>.s3.amazonaws.com<bucket path>`
- URLs are rewritten only through `baseurl`: nothing filters `the_content` or the srcset, so attachment URLs, sizes and the images inserted into new posts carry the bucket URL from the moment they are made, and posts written earlier keep the `/wp-content/uploads/...` URLs they were saved with
- It writes nothing to the database. `_wp_attached_file` and `_wp_attachment_metadata` keep the path relative to the uploads folder, and the metadata gains a `filesize` the way core 6.0 and later already add it. Its own image editor leaves out the `filesize` core gives each size, which HyScribe writes as core does. The only option it reads is `s3_uploads_enabled`. A private attachment (a filter, `s3_uploads_is_attachment_private`) only changes an object's ACL and signs its URLs
- Deleting an attachment (`delete_attachment`) deletes the original and each size; the uniqueness of a name is checked against a prefix listing of the bucket (`pre_wp_unique_filename_file_list`); a sideload is moved through the uploads' `tmp/` folder; image metadata is read from a local copy; `wp_resource_hints` adds the bucket URL as a `dns-prefetch` hint

## Decision

- **Model**: S3 Uploads. The database is unchanged: `_wp_attached_file`, `_wp_attachment_metadata`, `upload_path`, `upload_url_path` and post content keep what PHP WordPress with local files writes, and the URLs HyScribe makes are those S3 Uploads makes from the same bucket. Nothing new is written to the database, so the switch back needs only that plugin and the same bucket. WP Offload Media: HyScribe never writes its table; reading it is a separate, later item
- **Backends**: the S3 API (Amazon S3, Cloudflare R2, Backblaze B2, DigitalOcean Spaces, Wasabi, MinIO, Ceph, Google Cloud Storage's interoperability API) and Azure Blob Storage, chosen with `STORAGE=local|s3|azure`; `local` is the default and today's behaviour
- **Not in this release**: plugins' and themes' public assets, private media and signed URLs, WP Offload Media's table, native GCS, multisite
- **Not built**: a local disk cache of bucket reads (`STORAGE_LOCAL_CACHE`); proxy mode streams every read from the store
- **Credentials**: static keys (`STORAGE_CREDENTIALS=keys`, the default) or the host's role (`instance`: AWS IMDSv2 or the container credentials endpoint, Azure managed identity), each in a code path separate from any fetch a user can reach
- **No cloud SDK crate**: Signature Version 4 and Azure's Shared Key signing are written in HyScribe, over the TLS and HTTP crates already in the tree, tested with the providers' published vectors. A new crate needs a cargo vet audit as any other
- **Serving**: with `STORAGE_PUBLIC_URL` set (public URL mode) every URL for an upload uses it, as the bucket URL of S3 Uploads is used, and a request that still reaches `/wp-content/uploads/...` is answered 301 to it; without it (proxy mode) HyScribe streams the object from the store with the ranges, validators and type rules of local files
- **Keys and URLs**: an object's key is `STORAGE_PREFIX` (default `uploads`) followed by the file's path relative to the uploads folder, the value of `_wp_attached_file`. A media URL is `STORAGE_PUBLIC_URL`, `/`, `STORAGE_PREFIX`, `/` and that path, which is S3 Uploads' `bucket URL/uploads/...` for the default prefix. A site whose `S3_UPLOADS_BUCKET` carries a path sets `STORAGE_PREFIX` to that path followed by `uploads`, and a public URL that maps to the bucket's root; the setup wizard converts the constants and says when a `S3_UPLOADS_BUCKET_URL` has no such equivalent
- **Where the code lives**: the signing, the store clients and their parsers in a crate of their own, `hyscribe-storage`; the uploads, in `hyscribe-http`, reach the store through one trait. The local backend is that trait over the code of today's uploads (the descriptor walk, the files written under a temporary name and linked), unchanged

### Configuration

`STORAGE`, `STORAGE_BUCKET` (the container's name for Azure), `STORAGE_PREFIX`, `STORAGE_REGION`, `STORAGE_ENDPOINT` (empty for AWS or Azure's default), `STORAGE_PATH_STYLE`, `STORAGE_CREDENTIALS`, `STORAGE_ACCESS_KEY_ID`, `STORAGE_SECRET_ACCESS_KEY`, `STORAGE_SESSION_TOKEN` (for Azure the account name, its key and an optional SAS token), `STORAGE_PUBLIC_URL`, `STORAGE_ACL`, `STORAGE_CACHE_CONTROL`, `STORAGE_ALLOW_PRIVATE_ENDPOINT`. A bad or missing key stops the start with a message that names the key and never its value. `./hyscribe storage check` tries the credentials, the bucket, a put, get, list and delete of a probe object and the public URL, and prints no secret. `./hyscribe storage push`, `pull` and `verify` move and compare a site's files with the bucket. `push --delete-local` reads each file back from the bucket and deletes the local file only when the bytes match byte for byte; it asks no question.

## Security

- The storage client is not the outbound client of ADR 0019: it connects only to the one configured endpoint, over TLS, and does not depend on `HTTP_OUTBOUND`. A plain HTTP endpoint is accepted only for a loopback or private address the operator names with `STORAGE_ALLOW_PRIVATE_ENDPOINT`, with a warning in the start log. No user input chooses the host, and a redirect from the store is never followed
- A key is built only from a relative path that passed the checks of local uploads (no `..`, no hidden name, no separator or NUL inside a name, a length limit, the Windows names) and is never taken from a request unchecked; proxy mode serves only keys under `STORAGE_PREFIX`
- Credentials live in `.env` or in the host's role, never in the database, a log line, an error page, the status panel, the output of `storage check` or a crash report; the types that hold them print `[redacted]` for `Debug`
- Responses are read within a size limit, and the XML of list and error bodies by a reader of our own, with a fuzz target (`storage_xml`) as every parser has; so are the head of a response and the credentials' JSON
- Instance credentials use IMDSv2 only (a session token first), from the fixed link-local address, with short timeouts and a size limit, never through a function a request can reach
- Bucket policy: least privilege, put, get, delete and list on the prefix only, no public write

## Consequences

- Several instances can share one bucket, and media can come from a CDN
- A put of every size is a network call: an upload takes longer than a local write. When the put of the original fails the upload fails and nothing is inserted; when the put of a size fails the original and the row stay and the attachment's metadata leaves that size out, as PHP does when it cannot write a size (the log names it), and nothing is taken back from the bucket after the row is inserted
- Personal data exports are never put in the bucket and are served from the uploads folder in both modes, never by a redirect; a read from the bucket holds one of 32 permits only while it runs, and a client that stops reading is cut off
- Uniqueness of a name is checked in the bucket, closed against a race by a conditional put (`If-None-Match: *`)
- A switch of `STORAGE_PUBLIC_URL` changes every media URL, so it flushes the page cache
- Tests need a store: MinIO for the S3 API and Azurite for Azure Blob Storage, each pinned by digest and started beside the databases by `reference/default-install/db.sh` with `HYSCRIBE_MINIO=on`, so no test needs a cloud account; both check every signature. Without them the tests that need them skip. The switch-back suite's bucket mode (`HYSCRIBE_SWITCH_BACK_STORAGE=s3`) runs the plugin itself, pinned by `reference/s3-uploads/composer.lock`, over the bucket HyScribe wrote: PHP reads every page and file, uploads the same files with the same metadata and URLs, and its deletes leave the bucket empty. R2, AWS and Azure are checked by hand before a release with a throwaway key
- Licence: S3 Uploads is GPL-2.0-or-later, compatible with AGPL-3.0-or-later (ADR 0004). The design above follows its behaviour; none of its code is copied, the AWS SDK it uses is not used, and only behaviour a database or a URL shows is reproduced

## Amendment (2027-01-02): conditional puts optional on S3

Backblaze B2 answers `501 NotImplemented` to `PutObject` carrying `If-None-Match: *`, so every upload and the first step of `hyscribe storage check` fail against it.

- **Setting**: `STORAGE_CONDITIONAL_PUT`, `yes` by default, for `STORAGE=s3` only (`STORAGE=azure` always honours conditional writes and refuses `no`). With `yes`, every S3 request stays byte for byte unchanged
- **With `no`**: a `Condition::Absent` put takes a per-key lock in the S3 store (bounded to puts under way, freed on drop after a return, error or panic, letting other keys run concurrently), sends `HEAD`, returns `Stored::Taken` without writing when an object exists, fails without writing on any other answer including `403`, and sends a plain `PUT` without `If-None-Match` only after a `404`
- **What this gives up**: atomic exclusion across processes. Two HyScribe instances writing to the same bucket, a concurrent `hyscribe storage push` or any other writer sharing the bucket can race between `HEAD` and `PUT` and overwrite an upload of the same name; every new object also costs an extra `HEAD` round trip
- **Why the site owner chooses it**: HyScribe never falls back silently on a 501, because giving up cross-process exclusion changes the deployment contract to a single writing instance and only the owner of the site knows the store's behaviour and whether more than one writer uses the bucket. `hyscribe storage check` points to `STORAGE_CONDITIONAL_PUT=no` and the storage guide on a 501 while the setting is `yes`, and states the single writer limit plainly when it is `no`
- **Testing**: covered by unit tests and MinIO tests for both `yes` and `no`. Backblaze B2 itself was not tested by us
