// SPDX-License-Identifier: AGPL-3.0-or-later

//! `hyscribe storage`: the store the uploads are kept in (ADR 0029).

use std::sync::Arc;

use hyscribe_config::Config;
use hyscribe_config::storage::{Bucket, Credentials, Storage};
use hyscribe_fetch::{System, host_roots};
use hyscribe_storage::azure::{self, Auth, Azure};
use hyscribe_storage::http::{Limits, Transport};
use hyscribe_storage::instance::{self, Aws, AwsSource, Identity};
use hyscribe_storage::s3::{Provider, S3, endpoint};
use hyscribe_storage::{Objects, check, public};

use hyscribe_http::uploads_sync;

use crate::Reply;

/// The client of the S3 bucket `bucket`, which signs with its keys.
pub(crate) fn client(bucket: &Bucket) -> Result<S3, String> {
    let credentials: Arc<dyn Provider> = match &bucket.credentials {
        Credentials::Keys {
            access_key_id,
            secret_access_key,
            session_token,
        } => Arc::new(hyscribe_storage::Credentials {
            access_key: access_key_id.clone(),
            secret: secret(secret_access_key),
            token: session_token.as_ref().map(secret),
        }),
        Credentials::Instance => Arc::new(aws_role(
            std::env::var("AWS_CONTAINER_CREDENTIALS_RELATIVE_URI").ok(),
        )),
        _ => return Err(unusable()),
    };
    let url = bucket.endpoint.as_deref();
    let names = (bucket.name.as_str(), bucket.region.as_str());
    let at = endpoint(url, names, bucket.path_style, bucket.allow_private_endpoint)
        .map_err(|_| "STORAGE_ENDPOINT cannot be used".to_string())?;
    let transport = Transport::new(at, host_roots(), Arc::new(System), Limits::default());
    let names = (bucket.name.clone(), bucket.region.clone());
    let store = S3::new(transport, names, bucket.path_style, credentials);
    Ok(store.with_conditional_put(bucket.conditional_put))
}

fn secret(secret: &hyscribe_config::Secret) -> hyscribe_storage::Secret {
    hyscribe_storage::Secret::new(secret.expose().to_string())
}

/// The error of a bucket whose credentials do not fit its kind of store.
fn unusable() -> String {
    "the credentials do not fit this store".into()
}

/// The role of an AWS host: the container credentials endpoint when
/// `relative` is given (`AWS_CONTAINER_CREDENTIALS_RELATIVE_URI`), else the
/// instance metadata service.
pub(crate) fn aws_role(relative: Option<String>) -> Aws {
    let (at, source) = match relative {
        Some(path) => (instance::container_endpoint(), AwsSource::Container(path)),
        None => (instance::metadata_endpoint(), AwsSource::Metadata),
    };
    Aws::new(platform(at), source)
}

/// A transport to the metadata service of the platform at `at`.
fn platform(at: hyscribe_storage::http::Endpoint) -> Transport {
    Transport::new(at, host_roots(), Arc::new(System), instance::limits())
}

/// The client of the Azure container `bucket`, which signs with the account
/// key, or sends a shared access signature.
pub(crate) fn azure_client(bucket: &Bucket) -> Result<Azure, String> {
    let auth = match &bucket.credentials {
        Credentials::Keys {
            access_key_id: account,
            secret_access_key,
            session_token: None,
        } => Auth::Key {
            account: account.clone(),
            key: secret(secret_access_key),
        },
        Credentials::Sas { account, token } => Auth::Sas {
            account: account.clone(),
            token: secret(token),
        },
        Credentials::Managed { account } => Auth::Bearer {
            account: account.clone(),
            tokens: Arc::new(Identity::new(platform(instance::metadata_endpoint()))),
        },
        _ => return Err(unusable()),
    };
    let account = match &auth {
        Auth::Key { account, .. } | Auth::Sas { account, .. } | Auth::Bearer { account, .. } => {
            account.as_str()
        }
    };
    let at = azure::endpoint(
        bucket.endpoint.as_deref(),
        account,
        bucket.allow_private_endpoint,
    )
    .map_err(|_| "STORAGE_ENDPOINT cannot be used".to_string())?;
    let transport = Transport::new(at, host_roots(), Arc::new(System), Limits::default());
    Ok(Azure::new(
        transport,
        bucket.name.clone(),
        auth,
        bucket.path_style,
    ))
}

/// The objects of a bucket and the bucket's configuration.
type Kept<'a> = (Arc<dyn Objects>, &'a Bucket);

/// The objects of the bucket of `storage`, `None` for the uploads folder.
pub(crate) fn objects(storage: &Storage) -> Result<Option<Kept<'_>>, String> {
    Ok(match storage {
        Storage::Local => None,
        Storage::S3(bucket) => Some((Arc::new(client(bucket)?) as Arc<dyn Objects>, bucket)),
        Storage::Azure(bucket) => Some((Arc::new(azure_client(bucket)?) as _, bucket)),
    })
}

/// The uploads of `config` (ADR 0029): the folder `dir`, or the bucket.
pub(crate) fn uploads(
    config: &Config,
    dir: std::path::PathBuf,
) -> Result<hyscribe_http::Uploads, String> {
    let Some((objects, bucket)) = objects(&config.storage)? else {
        return Ok(hyscribe_http::Uploads::new(
            dir,
            config.upload_max_size,
            config.image_limits,
        ));
    };
    let uploads = hyscribe_http::Uploads::bucket(
        objects,
        bucket,
        config.upload_max_size,
        config.image_limits,
    );
    Ok(uploads.with_exports_in(dir))
}

/// Whether the address uploads are fetched from is not the one the last
/// start used (a bucket's public URL, or none), remembered in `marker`: the
/// cached pages hold the old address.
pub(crate) fn address_changed(config: &Config, marker: &std::path::Path) -> bool {
    let public = config
        .storage
        .bucket()
        .and_then(|bucket| bucket.public_url.clone());
    let now = public.unwrap_or_default();
    let before = std::fs::read_to_string(marker).unwrap_or_default();
    let changed = before != now;
    if changed {
        let folder = marker.parent().map(hyscribe_ext::installed::private_dir);
        if let Err(error) = folder
            .unwrap_or(Ok(()))
            .and_then(|()| hyscribe_ext::installed::replace(marker, now.as_bytes()))
        {
            eprintln!("cannot write the uploads address kept in cache/: {error}");
        }
    }
    changed
}

/// Empties the page `cache`, when there is one, if the address uploads are
/// fetched from changed since the last start.
pub(crate) fn purge_if_moved(
    config: &Config,
    marker: &std::path::Path,
    cache: Option<&hyscribe_http::PageCache>,
) {
    let moved = address_changed(config, marker);
    cache
        .filter(|_| moved)
        .into_iter()
        .for_each(hyscribe_http::PageCache::purge);
}

/// Where the uploads are kept, for the start log and `config check`.
pub(crate) fn summary(config: &Config) -> String {
    let (kind, bucket) = match &config.storage {
        Storage::Local => return "in the uploads folder".into(),
        Storage::S3(bucket) => ("s3 bucket", bucket),
        Storage::Azure(bucket) => ("azure container", bucket),
    };
    let served = match &bucket.public_url {
        Some(_) => "public URL mode",
        None => "proxy mode",
    };
    // A plain http: endpoint passed the check for a private address.
    let plain = match bucket
        .endpoint
        .as_deref()
        .is_some_and(|url| url.starts_with("http://"))
    {
        true => ", plain http to the store",
        false => "",
    };
    format!(
        "in {kind} {}/{}, {served}{plain}",
        bucket.name,
        bucket.prefix.as_str()
    )
}

/// `hyscribe storage <command>`, for the uploads folder `dir`.
pub(crate) fn run(
    config: &Config,
    dir: &std::path::Path,
    command: &crate::StorageCommand,
    stamp: u64,
) -> Result<Reply, String> {
    use crate::StorageCommand::{Check, Pull, Push, Verify};
    let Some((objects, bucket)) = objects(&config.storage)? else {
        return match command {
            Check => check(config, stamp),
            _ => Err("STORAGE is local: there is no bucket to sync with".into()),
        };
    };
    let job = |jobs: usize| uploads_sync::Job {
        objects: &*objects,
        prefix: &bucket.prefix,
        cache_control: &bucket.cache_control,
        acl: bucket.acl.as_deref(),
        dir,
        jobs,
    };
    let report = match *command {
        Check => return check(config, stamp),
        Push {
            dry_run,
            delete_local,
            jobs,
        } => uploads_sync::push(&job(jobs), dry_run, delete_local),
        Pull { dry_run, jobs } => uploads_sync::pull(&job(jobs), dry_run),
        Verify { jobs } => uploads_sync::verify(&job(jobs)),
    }?;
    Ok(Reply {
        text: report.text,
        code: u8::from(report.failed),
    })
}

/// `hyscribe storage check`: the probe object put, read, listed and
/// deleted, and the public URL asked for it; exit 1 when a step fails.
pub(crate) fn check(config: &Config, stamp: u64) -> Result<Reply, String> {
    let Some((store, bucket)) = objects(&config.storage)? else {
        return Ok(Reply::text(
            "STORAGE is local: the uploads are kept in the uploads folder, nothing to check.\n"
                .into(),
        ));
    };
    let asked = |path: &str| {
        let given = (
            host_roots(),
            Arc::new(System) as Arc<dyn hyscribe_fetch::Net>,
        );
        let base = bucket.public_url.as_deref().unwrap_or_default();
        public::fetch(base, path, given, bucket.allow_private_endpoint)
    };
    let fetch: Option<&check::Fetch<'_>> = bucket.public_url.as_ref().map(|_| &asked as _);
    let report = check::run(
        &*store,
        &bucket.prefix,
        stamp,
        bucket.conditional_put,
        fetch,
    );
    let place = match &config.storage {
        Storage::Azure(_) => format!("azure: container {}", bucket.name),
        _ => format!("s3: bucket {} in {}", bucket.name, bucket.region),
    };
    let head = format!(
        "STORAGE is {place}, {}\n",
        match bucket.public_url {
            Some(_) => "public URL mode",
            None => "proxy mode",
        }
    );
    let tail = match report.passed() {
        true => "The store works.\n",
        false => "The store does not work as the uploads need.\n",
    };
    Ok(Reply {
        text: format!("{head}{}{tail}", report.text()),
        code: u8::from(!report.passed()),
    })
}

#[cfg(test)]
mod tests;
