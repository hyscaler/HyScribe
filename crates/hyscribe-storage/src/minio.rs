// SPDX-License-Identifier: AGPL-3.0-or-later

//! The MinIO and Azurite containers `reference/default-install/db.sh up`
//! starts, for the tests that need a store that verifies every signature.
//! Only tests call it: a missing container stops the test with a message.

#![allow(clippy::expect_used)]

/// The test keys `db.sh` gives the container.
pub const ACCESS_KEY: &str = "hyscribe-test";
/// The secret of [`ACCESS_KEY`].
pub const SECRET_KEY: &str = "reference-only-secret";

/// The file `db.sh up` writes beside the database socket of the test port
/// when `HYSCRIBE_MINIO=on` started the container.
fn endpoint_file() -> String {
    endpoint_named("minio")
}

fn endpoint_named(store: &str) -> String {
    let port = std::env::var("HYSCRIBE_TEST_DB_PORT").unwrap_or("33061".into());
    let tmp = std::env::var("TMPDIR").unwrap_or("/tmp".into());
    format!("{tmp}/hyscribe-db-{port}/{store}.endpoint")
}

/// The container's URL. Panics without the file: only a test that
/// [`with_minio`] runs may call it.
pub fn endpoint_url() -> String {
    let file = endpoint_file();
    let url = std::fs::read_to_string(&file);
    let url = url.expect("start the databases with HYSCRIBE_MINIO=on");
    url.trim().to_string()
}

/// Runs `body` when the container is up, and skips it when
/// `db.sh up` left MinIO out.
pub fn with_minio(body: impl FnOnce()) {
    let up = std::path::Path::new(&endpoint_file()).exists();
    up.then_some(body).into_iter().for_each(|body| body());
}

/// A client of the bucket `name` in the container, the bucket made if it is
/// not there.
pub fn bucket(name: &str) -> crate::s3::S3 {
    use crate::http::{Limits, Transport};
    let url = endpoint_url();
    let (region, names) = ("us-east-1", (name, "us-east-1"));
    let endpoint = crate::s3::endpoint(Some(&url), names, true, true);
    let endpoint = endpoint.expect("the container's address is not usable");
    let net = std::sync::Arc::new(hyscribe_fetch::System);
    let transport = Transport::new(
        endpoint,
        hyscribe_fetch::RootCertStore::empty(),
        net,
        Limits::default(),
    );
    let keys = crate::Credentials {
        access_key: ACCESS_KEY.into(),
        secret: crate::Secret::new(SECRET_KEY.into()),
        token: None,
    };
    let names = (name.to_string(), region.to_string());
    let client = crate::s3::S3::new(transport, names, true, std::sync::Arc::new(keys));
    // A bucket made by an earlier run is fine.
    let _ = client.create_bucket();
    client
}

/// Azurite's well known account.
pub const AZURE_ACCOUNT: &str = "devstoreaccount1";
/// The key of [`AZURE_ACCOUNT`], published in Azurite's documentation.
pub const AZURE_KEY: &str =
    "Eby8vdM02xNOcqFlqUwJPLlmEtlCDXJ1OUzFT50uSRZ6IFsuFq2UVErCz4I6tq/K1SZFPTOtr/KBHBeksoGMGw==";

/// Runs `body` when Azurite is up, and skips it when `db.sh up` left it out.
pub fn with_azurite(body: impl FnOnce()) {
    let up = std::path::Path::new(&endpoint_named("azurite")).exists();
    up.then_some(body).into_iter().for_each(|body| body());
}

/// Azurite's URL. Panics without the file, as [`endpoint_url`] does.
pub fn azurite_url() -> String {
    let file = endpoint_named("azurite");
    let url = std::fs::read_to_string(&file).expect("start the databases with HYSCRIBE_MINIO=on");
    url.trim().to_string()
}

/// A client of the container `name` in Azurite, the container made if it is
/// not there.
pub fn container(name: &str) -> crate::azure::Azure {
    use crate::azure::{Auth, Azure, endpoint};
    use crate::http::{Limits, Transport};
    let file = endpoint_named("azurite");
    let url = std::fs::read_to_string(&file).expect("start the databases with HYSCRIBE_MINIO=on");
    let at = endpoint(Some(url.trim()), AZURE_ACCOUNT, true)
        .expect("the emulator's address is not usable");
    let net = std::sync::Arc::new(hyscribe_fetch::System);
    let transport = Transport::new(
        at,
        hyscribe_fetch::RootCertStore::empty(),
        net,
        Limits::default(),
    );
    let auth = Auth::Key {
        account: AZURE_ACCOUNT.into(),
        key: crate::Secret::new(AZURE_KEY.into()),
    };
    let client = Azure::new(transport, name.into(), auth, true);
    // A container made by an earlier run is fine.
    let _ = client.create_container();
    client
}
