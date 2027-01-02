# Keeping uploads in a bucket

By default HyScribe keeps uploads in the uploads folder. With `STORAGE=s3` or `STORAGE=azure` it keeps them in an object store instead, the way Human Made's S3 Uploads plugin does for PHP WordPress: the database is unchanged, so a site on `STORAGE=s3` can be switched back to PHP WordPress with that plugin and the same bucket (see [switching.md](switching.md)). S3 Uploads does not read Azure: a site on `STORAGE=azure` first brings its files back with `storage pull`. Several HyScribe instances can then share one bucket, and media can come from a CDN.

HyScribe writes nothing to the database that S3 Uploads would not write. It keeps `_wp_attached_file` and `_wp_attachment_metadata` as WordPress does, and the object for a file is `STORAGE_PREFIX`, a slash and that relative path.

Plugin and theme assets are not offloaded: they are served from the `plugins/` and `themes/` folders as before. Private media and signed URLs are not supported.

HyScribe is tested against MinIO and Azurite, and not yet against a real account at any provider: run `./hyscribe storage check` on yours before you move a site.

## Keys

All keys go in `.env` (see [configuration.md](configuration.md)). A missing or bad key stops the start with a message that names the key and never its value.

| Key | Default | What it does |
| --- | --- | --- |
| `STORAGE` | `local` | `local`, `s3` or `azure` |
| `STORAGE_BUCKET` | | The bucket, or for Azure the container (3 to 63 lower case letters, digits and single hyphens) |
| `STORAGE_PREFIX` | `uploads` | The key prefix, folder names joined by `/`. A site whose `S3_UPLOADS_BUCKET` carries a path sets it to that path followed by `uploads` |
| `STORAGE_REGION` | | The region, such as `us-east-1`. Required for S3, not used for Azure. R2 takes `auto` |
| `STORAGE_ENDPOINT` | | The store's address, `https://host[:port]` and nothing after it. Empty for AWS, or for Azure `https://<account>.blob.core.windows.net` |
| `STORAGE_PATH_STYLE` | `no`, `yes` with an endpoint | Address the bucket in the path (`host/bucket/key`), as most S3 compatible stores want, not in the host name |
| `STORAGE_CONDITIONAL_PUT` | `yes` | Send `If-None-Match: *` with each new object on S3 so two uploads of one name never replace each other. `no` checks with `HEAD` under an in-process lock instead, for stores such as Backblaze B2 that answer 501; only one instance, and no `storage push` beside it, may write to the bucket. `STORAGE=s3` only (`STORAGE=azure` refuses `no`) |
| `STORAGE_CREDENTIALS` | `keys` | `keys`, or `instance` for the host's role |
| `STORAGE_ACCESS_KEY_ID` | | S3: the access key id. Azure: the storage account's name |
| `STORAGE_SECRET_ACCESS_KEY` | | S3: the secret. Azure: the account key as the portal shows it (base64) |
| `STORAGE_SESSION_TOKEN` | | S3: the token of temporary keys. Azure: a shared access signature, instead of the account key |
| `STORAGE_PUBLIC_URL` | | The address visitors fetch uploads from. Set: public URL mode. Empty: proxy mode |
| `STORAGE_ACL` | `none` | A canned ACL put with each object (`public-read`, `private`, `authenticated-read`, `bucket-owner-read`, `bucket-owner-full-control`). Azure takes `none` only |
| `STORAGE_CACHE_CONTROL` | `public, max-age=31536000, immutable` | The `Cache-Control` put with each object |
| `STORAGE_ALLOW_PRIVATE_ENDPOINT` | `no` | Allow `http://` to `localhost` or a private address, for MinIO or an emulator. A public host always needs `https://` |

## Serving uploads

- Public URL mode: with `STORAGE_PUBLIC_URL` set, every URL HyScribe makes for an upload uses it, as the bucket URL of S3 Uploads is used. A URL is `STORAGE_PUBLIC_URL`, `/`, `STORAGE_PREFIX`, `/` and the path. A request that still reaches `/wp-content/uploads/...` (a post written before the move) is answered `301` to it. Changing `STORAGE_PUBLIC_URL` changes every media URL, so HyScribe empties its page cache at the next start
- Proxy mode: with it empty, HyScribe streams the object from the store with `Range`, `If-Modified-Since`, `If-None-Match` and `If-Range`, and the same type, `nosniff` and download rules as local files. Nothing is buffered whole, 32 reads from the store run at once at most (a request waits a second for its turn, then answers `503`, as it does while the store cannot be reached; a client that stops reading is cut off after a minute), and only keys under the prefix are served

## Checking the setup

```
./hyscribe storage check
```

writes a probe object twice, reads (a range), lists and deletes it, and asks the public URL for it when there is one. With `STORAGE_CONDITIONAL_PUT=yes` (the default), the second put must be refused by the store, which shows it honours `If-None-Match`, as uploads need so that two of one name never replace each other; if the first write answers 501, the report notes that the store may not know conditional writes and points to `STORAGE_CONDITIONAL_PUT=no`. With `STORAGE_CONDITIONAL_PUT=no`, HyScribe itself looks whether the name is free before writing and the second step prints the single writer limit. It prints each step's result and never a secret. It exits 1 when a step fails.

## Moving a site

```
./hyscribe storage push --dry-run
./hyscribe storage push --jobs 8
./hyscribe storage verify
./hyscribe storage pull
```

- `push` puts every file of the uploads folder the bucket lacks or holds at another size, with the type, cache control and ACL a new upload gets, and checks the size of each in the bucket. A run that stopped goes on where it did. `--delete-local` reads each file back and deletes the local file only when the bytes match byte for byte; it asks no question first, so run `storage verify` or `--dry-run` before you rely on it. Personal data export files (`wp-personal-data-exports/`) are never put in the bucket: they stay in the uploads folder and are served from it in both modes. A file over 256 MiB is reported and not put
- `pull` writes the files of the bucket the folder lacks, each under a temporary name linked to its own. A file the folder holds at another size is left and reported
- `verify` reads both sides and reports what is in one only, what differs in size and what differs in bytes. It exits 1 on any difference
- `--jobs N` (default 4, at most 32) sets how many files are worked on at once; each running job holds one file in memory. Files with hidden names, links and anything that is not a plain file are left out and listed

Push before you change `STORAGE`, then switch, so that no post points at a file that is not there yet. Posts keep their old `/wp-content/uploads/...` URLs, which answer `301` in public URL mode or are streamed in proxy mode.

## Settings

Settings, Media shows where the uploads are kept, read only. Everything is set in `.env`.

## Providers

### Amazon S3

```
STORAGE=s3
STORAGE_BUCKET=my-site-media
STORAGE_REGION=eu-west-1
STORAGE_ACCESS_KEY_ID=...
STORAGE_SECRET_ACCESS_KEY=...
STORAGE_PUBLIC_URL=https://my-site-media.s3.eu-west-1.amazonaws.com
```

Give the user put, get, delete and list on the bucket's prefix only, and make the objects readable by the public (a bucket policy), or put CloudFront in front and use its address as `STORAGE_PUBLIC_URL`. On an EC2 instance or an ECS task use `STORAGE_CREDENTIALS=instance` and leave the keys out: HyScribe reads the role's credentials from the instance metadata service (IMDSv2) or the container credentials endpoint and renews them before they end. EKS Pod Identity and IRSA (web identity tokens) are not supported: on EKS use keys.

### Cloudflare R2

```
STORAGE=s3
STORAGE_BUCKET=my-site-media
STORAGE_REGION=auto
STORAGE_ENDPOINT=https://<account id>.r2.cloudflarestorage.com
STORAGE_PATH_STYLE=yes
STORAGE_ACL=none
STORAGE_PUBLIC_URL=https://media.example.com
```

Make an R2 API token with object read and write on the bucket, and connect a custom domain to the bucket for `STORAGE_PUBLIC_URL`. R2 has no ACLs, so leave `STORAGE_ACL` at `none`.

### Backblaze B2

```
STORAGE=s3
STORAGE_BUCKET=my-site-media
STORAGE_REGION=us-west-004
STORAGE_ENDPOINT=https://s3.us-west-004.backblazeb2.com
STORAGE_PATH_STYLE=yes
STORAGE_CONDITIONAL_PUT=no
```

Backblaze B2 answers 501 `NotImplemented` to `PutObject` with `If-None-Match: *`, so set `STORAGE_CONDITIONAL_PUT=no` to let HyScribe check whether a key exists with `HEAD` under an in-process lock instead. That check guards against races within one process only, so run only one HyScribe instance writing to the bucket and do not run `hyscribe storage push` beside it.

Use an application key limited to the bucket, with the region in the endpoint of the bucket's S3 API. For a public bucket use the friendly URL (`https://f004.backblazeb2.com/file/my-site-media`) or a CDN as `STORAGE_PUBLIC_URL`; the prefix goes after it. Backblaze B2 itself was not tested by us, so run `./hyscribe storage check` on your bucket before moving a site.

### DigitalOcean Spaces

```
STORAGE=s3
STORAGE_BUCKET=my-site-media
STORAGE_REGION=nyc3
STORAGE_ENDPOINT=https://nyc3.digitaloceanspaces.com
STORAGE_ACL=public-read
STORAGE_PUBLIC_URL=https://my-site-media.nyc3.cdn.digitaloceanspaces.com
```

### MinIO and other S3 compatible stores

```
STORAGE=s3
STORAGE_BUCKET=media
STORAGE_REGION=us-east-1
STORAGE_ENDPOINT=http://minio.internal:9000
STORAGE_ALLOW_PRIVATE_ENDPOINT=yes
STORAGE_PATH_STYLE=yes
```

Plain `http://` is accepted only for `localhost` or a private address, only with `STORAGE_ALLOW_PRIVATE_ENDPOINT=yes`, and the start log says so. The same shape serves Wasabi, Ceph and Google Cloud Storage's interoperability API.

### Azure Blob Storage

```
STORAGE=azure
STORAGE_BUCKET=media
STORAGE_ACCESS_KEY_ID=mystorageaccount
STORAGE_SECRET_ACCESS_KEY=<account key>
STORAGE_PUBLIC_URL=https://mystorageaccount.blob.core.windows.net/media
```

`STORAGE_BUCKET` is the container. In place of the account key, set `STORAGE_SESSION_TOKEN` to a shared access signature with read, write, delete and list on the container and leave the secret out. On an Azure VM or app with a managed identity use `STORAGE_CREDENTIALS=instance` with the account's name in `STORAGE_ACCESS_KEY_ID` and no secret, and give the identity the Storage Blob Data Contributor role on the container. Blobs are put as block blobs with the cache control set.

## Safety

- HyScribe connects only to the one endpoint you configure, over TLS, and does not need `HTTP_OUTBOUND`. No request chooses the host, and a redirect from the store is not followed
- Object keys are built only from the checked relative path of an upload, never from a request as it is
- Credentials are read from `.env` or the host's role. They are never written to the database, the log, an error page or the output of `storage check`
- Delete the original and every size when a media file is deleted. A failed delete of an object is logged and does not fail the deletion in the database, so an object can be left behind: `storage verify` lists such objects as in the bucket only
