// SPDX-License-Identifier: AGPL-3.0-or-later

//! Where uploads are kept (ADR 0029): the `STORAGE_*` keys.

use std::collections::HashMap;

use hyscribe_storage::Prefix;
use hyscribe_storage::azure::{valid_account, valid_container, valid_key};
use hyscribe_storage::http::{Endpoint, EndpointError};
use hyscribe_storage::s3::valid_bucket;

use crate::{ConfigError, Secret, boolean, invalid};

/// The default `Cache-Control` of an upload: names are unique, so a file
/// never changes under its name.
pub const DEFAULT_CACHE_CONTROL: &str = "public, max-age=31536000, immutable";

/// The canned ACLs a request may carry.
const ACLS: [&str; 5] = [
    "public-read",
    "private",
    "authenticated-read",
    "bucket-owner-read",
    "bucket-owner-full-control",
];

/// `STORAGE`: where uploads are kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Storage {
    /// The uploads folder, as before.
    Local,
    /// A bucket of an S3 API store.
    S3(Bucket),
    /// A container of Azure Blob Storage.
    Azure(Bucket),
}

impl Storage {
    /// The bucket or container, none for the uploads folder.
    pub fn bucket(&self) -> Option<&Bucket> {
        match self {
            Storage::Local => None,
            Storage::S3(bucket) | Storage::Azure(bucket) => Some(bucket),
        }
    }
}

/// How requests to the store are signed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Credentials {
    /// `STORAGE_ACCESS_KEY_ID`, `STORAGE_SECRET_ACCESS_KEY` and, for
    /// temporary ones, `STORAGE_SESSION_TOKEN`.
    Keys {
        /// The access key id.
        access_key_id: String,
        /// The secret access key.
        secret_access_key: Secret,
        /// The session token.
        session_token: Option<Secret>,
    },
    /// A shared access signature of an Azure storage account:
    /// `STORAGE_ACCESS_KEY_ID` is the account, `STORAGE_SESSION_TOKEN` the
    /// token.
    Sas {
        /// The storage account.
        account: String,
        /// The token, the query string of a signed request.
        token: Secret,
    },
    /// The role of the host the service runs on (AWS).
    Instance,
    /// The managed identity of the host the service runs on (Azure), for
    /// the storage account `STORAGE_ACCESS_KEY_ID` names.
    Managed {
        /// The storage account.
        account: String,
    },
}

/// A bucket and how to reach it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bucket {
    /// `STORAGE_BUCKET`.
    pub name: String,
    /// `STORAGE_PREFIX`: the key prefix of uploads, `uploads` by default.
    pub prefix: Prefix,
    /// `STORAGE_REGION`: `auto` for R2.
    pub region: String,
    /// `STORAGE_ENDPOINT`: the store's base URL; none for AWS.
    pub endpoint: Option<String>,
    /// `STORAGE_PATH_STYLE`: the bucket in the path, not the host. Default
    /// on when there is an endpoint, off for AWS.
    pub path_style: bool,
    /// `STORAGE_CONDITIONAL_PUT`: whether S3 puts send `If-None-Match: *`.
    /// On by default; off checks with `HEAD` under an in-process lock instead,
    /// and is refused for Azure.
    pub conditional_put: bool,
    /// `STORAGE_CREDENTIALS` and the keys.
    pub credentials: Credentials,
    /// `STORAGE_PUBLIC_URL`: where visitors fetch uploads from, none for
    /// proxy mode, where HyScribe serves them.
    pub public_url: Option<String>,
    /// `STORAGE_ACL`: a canned ACL, none by default.
    pub acl: Option<String>,
    /// `STORAGE_CACHE_CONTROL`.
    pub cache_control: String,
    /// `STORAGE_ALLOW_PRIVATE_ENDPOINT`: accepts a plain HTTP endpoint on
    /// the operator's own network.
    pub allow_private_endpoint: bool,
}

/// `STORAGE_PUBLIC_URL` as one base URL without a trailing slash, over
/// HTTPS, or plain HTTP where the operator allowed a private endpoint.
fn public_url(url: &str, allow_plain: bool) -> Result<String, ConfigError> {
    let key = "STORAGE_PUBLIC_URL";
    let rest = match url.strip_prefix("https://") {
        Some(rest) => rest,
        None if allow_plain => url.strip_prefix("http://").unwrap_or_default(),
        None => return Err(invalid(key, "must be an https: URL")),
    };
    let host = rest.split('/').next().unwrap_or_default();
    let graphic = |byte: u8| byte.is_ascii_graphic() && !b"?#\\@".contains(&byte);
    let valid = !host.is_empty() && !host.starts_with(['.', ':']) && rest.bytes().all(graphic);
    match valid {
        true => Ok(url.trim_end_matches('/').to_string()),
        false => Err(invalid(
            key,
            "must be a URL with a host and an optional path, no query, fragment or user",
        )),
    }
}

/// A secret value: printable ASCII with no space, at most 2048 bytes.
fn secret(key: &'static str, value: &str) -> Result<String, ConfigError> {
    let valid = value.len() <= 2048 && value.bytes().all(|byte| byte.is_ascii_graphic());
    match valid {
        true => Ok(value.to_string()),
        false => Err(invalid(key, "must be printable characters with no space")),
    }
}

/// The keys that sign for S3: the key id and its secret, and a session
/// token for temporary ones.
fn s3_keys<'v>(get: &dyn Fn(&str) -> Option<&'v str>) -> Result<Credentials, ConfigError> {
    let required = |key: &'static str| get(key).ok_or(ConfigError::Missing(key));
    Ok(Credentials::Keys {
        access_key_id: secret("STORAGE_ACCESS_KEY_ID", required("STORAGE_ACCESS_KEY_ID")?)?,
        secret_access_key: Secret::new(secret(
            "STORAGE_SECRET_ACCESS_KEY",
            required("STORAGE_SECRET_ACCESS_KEY")?,
        )?),
        session_token: match get("STORAGE_SESSION_TOKEN") {
            Some(token) => Some(Secret::new(secret("STORAGE_SESSION_TOKEN", token)?)),
            None => None,
        },
    })
}

/// `STORAGE_ACCESS_KEY_ID` as the name of an Azure storage account.
fn azure_account<'v>(get: &dyn Fn(&str) -> Option<&'v str>) -> Result<String, ConfigError> {
    let account =
        get("STORAGE_ACCESS_KEY_ID").ok_or(ConfigError::Missing("STORAGE_ACCESS_KEY_ID"))?;
    match valid_account(account) {
        true => Ok(account.to_string()),
        false => Err(invalid(
            "STORAGE_ACCESS_KEY_ID",
            "must be the storage account's name: 3 to 24 lower case letters and digits",
        )),
    }
}

/// The keys that sign for Azure: the account with its key, or with a shared
/// access signature in the session token's place.
fn azure_keys<'v>(get: &dyn Fn(&str) -> Option<&'v str>) -> Result<Credentials, ConfigError> {
    let account = azure_account(get)?;
    match (
        get("STORAGE_SECRET_ACCESS_KEY"),
        get("STORAGE_SESSION_TOKEN"),
    ) {
        (Some(key), None) if valid_key(key) => Ok(Credentials::Keys {
            access_key_id: account,
            secret_access_key: Secret::new(key),
            session_token: None,
        }),
        (Some(_), None) => Err(invalid(
            "STORAGE_SECRET_ACCESS_KEY",
            "must be the account key as the portal shows it, in base64",
        )),
        (None, Some(token)) => Ok(Credentials::Sas {
            account,
            token: Secret::new(secret("STORAGE_SESSION_TOKEN", token)?),
        }),
        (Some(_), Some(_)) => Err(invalid(
            "STORAGE_SESSION_TOKEN",
            "is set with STORAGE_SECRET_ACCESS_KEY: give the account key or a shared access signature, not both",
        )),
        (None, None) => Err(ConfigError::Missing("STORAGE_SECRET_ACCESS_KEY")),
    }
}

/// The storage keys of `values`, which may lack every other key.
pub fn storage(values: &HashMap<String, String>) -> Result<Storage, ConfigError> {
    let get = |key: &str| {
        values
            .get(key)
            .map(String::as_str)
            .filter(|value| !value.is_empty())
    };
    let azure = match get("STORAGE") {
        None | Some("local") => return Ok(Storage::Local),
        Some("s3") => false,
        Some("azure") => true,
        Some(_) => return Err(invalid("STORAGE", "must be local, s3 or azure")),
    };
    let required = |key: &'static str| get(key).ok_or(ConfigError::Missing(key));
    let name = required("STORAGE_BUCKET")?;
    let named = if azure {
        valid_container(name)
    } else {
        valid_bucket(name)
    };
    if !named {
        return Err(invalid(
            "STORAGE_BUCKET",
            if azure {
                "must be a container name: 3 to 63 lower case letters, digits and single hyphens"
            } else {
                "must be 3 to 63 lower case letters, digits, dots and hyphens"
            },
        ));
    }
    // Azure has no regions to name.
    let region = match azure {
        true => "",
        false => required("STORAGE_REGION")?,
    };
    let region_name = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-';
    if region.len() > 32 || !region.bytes().all(region_name) {
        return Err(invalid(
            "STORAGE_REGION",
            "must be a region name such as us-east-1",
        ));
    }
    let prefix = get("STORAGE_PREFIX").unwrap_or("uploads");
    let prefix = Prefix::new(prefix).ok_or_else(|| {
        invalid(
            "STORAGE_PREFIX",
            "must be folder names joined by /, with none at either end and no hidden or empty name",
        )
    })?;
    let allow_private_endpoint = boolean(
        get("STORAGE_ALLOW_PRIVATE_ENDPOINT"),
        "STORAGE_ALLOW_PRIVATE_ENDPOINT",
        false,
    )?;
    let endpoint = get("STORAGE_ENDPOINT");
    if let Some(url) = endpoint {
        Endpoint::parse(url, allow_private_endpoint).map_err(|err| match err {
            EndpointError::Syntax => invalid(
                "STORAGE_ENDPOINT",
                "must be an https: URL with a host and an optional port, and nothing after it",
            ),
            EndpointError::Plain => invalid(
                "STORAGE_ENDPOINT",
                "plain http: is accepted only for localhost or a private address, with STORAGE_ALLOW_PRIVATE_ENDPOINT=yes",
            ),
        })?;
    }
    // S3 stores at an address of their own are asked by path, Azure's by host.
    let path_style = boolean(
        get("STORAGE_PATH_STYLE"),
        "STORAGE_PATH_STYLE",
        endpoint.is_some() && !azure,
    )?;
    let conditional_put = boolean(
        get("STORAGE_CONDITIONAL_PUT"),
        "STORAGE_CONDITIONAL_PUT",
        true,
    )?;
    if azure && !conditional_put {
        return Err(invalid(
            "STORAGE_CONDITIONAL_PUT",
            "must be yes: Azure always honours conditional writes",
        ));
    }
    let credentials = match get("STORAGE_CREDENTIALS") {
        None | Some("keys") if azure => azure_keys(&get)?,
        None | Some("keys") => s3_keys(&get)?,
        Some("instance") => {
            // Azure's account is named, the identity is not asked for it.
            let keys = [
                "STORAGE_ACCESS_KEY_ID",
                "STORAGE_SECRET_ACCESS_KEY",
                "STORAGE_SESSION_TOKEN",
            ];
            let kept = if azure { 1 } else { 0 };
            if let Some(key) = keys.into_iter().skip(kept).find(|key| get(key).is_some()) {
                return Err(invalid(
                    key,
                    "is set with STORAGE_CREDENTIALS=instance, which uses the host's role",
                ));
            }
            match azure {
                false => Credentials::Instance,
                true => Credentials::Managed {
                    account: azure_account(&get)?,
                },
            }
        }
        Some(_) => return Err(invalid("STORAGE_CREDENTIALS", "must be keys or instance")),
    };
    let public_url = match get("STORAGE_PUBLIC_URL") {
        Some(url) => Some(public_url(url, allow_private_endpoint)?),
        None => None,
    };
    let acl = match (get("STORAGE_ACL"), azure) {
        (None | Some("none"), _) => None,
        (Some(_), true) => {
            return Err(invalid(
                "STORAGE_ACL",
                "must be none: Azure has no ACL for a blob",
            ));
        }
        (Some(acl), false) if ACLS.contains(&acl) => Some(acl.to_string()),
        (Some(_), false) => {
            return Err(invalid(
                "STORAGE_ACL",
                "must be none, public-read, private, authenticated-read, bucket-owner-read or bucket-owner-full-control",
            ));
        }
    };
    let cache_control = get("STORAGE_CACHE_CONTROL").unwrap_or(DEFAULT_CACHE_CONTROL);
    let header = |byte: u8| byte == b' ' || byte.is_ascii_graphic();
    if cache_control.len() > 256 || !cache_control.bytes().all(header) {
        return Err(invalid(
            "STORAGE_CACHE_CONTROL",
            "must be a Cache-Control value of printable characters",
        ));
    }
    let bucket = Bucket {
        name: name.to_string(),
        prefix,
        region: region.to_string(),
        endpoint: endpoint.map(String::from),
        path_style,
        conditional_put,
        credentials,
        public_url,
        acl,
        cache_control: cache_control.to_string(),
        allow_private_endpoint,
    };
    Ok(if azure {
        Storage::Azure(bucket)
    } else {
        Storage::S3(bucket)
    })
}

#[cfg(test)]
mod tests;
