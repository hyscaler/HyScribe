// SPDX-License-Identifier: AGPL-3.0-or-later

use std::collections::HashMap;

use hyscribe_storage::minio::{
    ACCESS_KEY, AZURE_ACCOUNT, AZURE_KEY, SECRET_KEY, azurite_url, endpoint_url, with_azurite,
    with_minio,
};

use super::*;

fn config(more: &[(&str, &str)]) -> Config {
    let mut values: HashMap<String, String> = [
        ("DB_NAME", "wordpress"),
        ("DB_USER", "wp"),
        ("STORAGE", "s3"),
        ("STORAGE_REGION", "us-east-1"),
        ("STORAGE_ENDPOINT", ""),
        ("STORAGE_ALLOW_PRIVATE_ENDPOINT", "yes"),
        ("STORAGE_ACCESS_KEY_ID", ACCESS_KEY),
        ("STORAGE_SECRET_ACCESS_KEY", SECRET_KEY),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value.to_string()))
    .collect();
    values.insert("STORAGE_ENDPOINT".into(), endpoint_url());
    values.extend(
        more.iter()
            .map(|(key, value)| (key.to_string(), value.to_string())),
    );
    hyscribe_config::from_map(&values).unwrap()
}

/// A bucket of its own, made as an operator would before a check.
fn bucket(name: &str) -> Config {
    let config = config(&[("STORAGE_BUCKET", name)]);
    let Storage::S3(bucket) = &config.storage else {
        panic!("s3");
    };
    // The bucket may exist from an earlier run.
    let _ = client(bucket).unwrap().create_bucket();
    config
}

#[test]
fn a_local_site_has_nothing_to_check() {
    let config = hyscribe_config::from_map(
        &[("DB_NAME", "wordpress"), ("DB_USER", "wp")]
            .into_iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect(),
    )
    .unwrap();
    let reply = check(&config, 1).unwrap();
    assert_eq!(reply.code, 0);
    assert!(reply.text.starts_with("STORAGE is local"));
}

#[test]
fn a_working_bucket_passes_in_proxy_mode() {
    with_minio(|| {
        let config = bucket("check-proxy");
        let reply = check(&config, 2).unwrap();
        assert_eq!(reply.code, 0, "{}", reply.text);
        assert_eq!(
            reply.text,
            "STORAGE is s3: bucket check-proxy in us-east-1, proxy mode\n\
             write: ok (23 bytes)\nconditional write: ok (an existing object is not overwritten)\nhead: ok (size matches)\nread: ok (a range of the object)\n\
             list: ok (the probe is listed)\ndelete: ok (removed)\ndeleted: ok (the probe is gone)\n\
             The store works.\n"
        );
    });
}

#[test]
fn a_public_url_that_does_not_serve_the_probe_fails_the_check() {
    with_minio(|| {
        // The container's objects are private, so its own URL is a public URL that answers 403.
        let url = endpoint_url();
        let public = format!("{url}/check-public");
        let config = config(&[
            ("STORAGE_BUCKET", "check-public"),
            ("STORAGE_PUBLIC_URL", &public),
        ]);
        let Storage::S3(made) = &config.storage else {
            panic!("s3");
        };
        let _ = client(made).unwrap().create_bucket();
        let reply = check(&config, 3).unwrap();
        assert_eq!(reply.code, 1);
        assert!(reply.text.contains("public URL mode"));
        assert!(
            reply.text.contains("public URL: failed (status 403)"),
            "{}",
            reply.text
        );
        assert!(
            reply
                .text
                .ends_with("The store does not work as the uploads need.\n")
        );
    });
}

#[test]
fn a_wrong_secret_or_missing_bucket_is_reported_without_the_secret() {
    with_minio(|| {
        let wrong = config(&[
            ("STORAGE_BUCKET", "check-proxy"),
            ("STORAGE_SECRET_ACCESS_KEY", "not-the-secret"),
        ]);
        let reply = check(&wrong, 4).unwrap();
        assert_eq!(reply.code, 1);
        assert!(
            reply
                .text
                .contains("write: failed (status 403, SignatureDoesNotMatch)"),
            "{}",
            reply.text
        );
        assert!(!reply.text.contains("not-the-secret") && !reply.text.contains(SECRET_KEY));
        let missing = config(&[("STORAGE_BUCKET", "check-no-such")]);
        let reply = check(&missing, 5).unwrap();
        assert!(
            reply
                .text
                .contains("write: failed (status 404, NoSuchBucket)"),
            "{}",
            reply.text
        );
    });
}

#[test]
fn a_role_that_does_not_fit_the_store_is_refused() {
    let mut config = offline(&[]);
    let sas = Credentials::Sas {
        account: "myaccount".into(),
        token: hyscribe_config::Secret::new("sv=1"),
    };
    let Storage::S3(bucket) = &mut config.storage else {
        panic!("s3");
    };
    bucket.credentials = sas;
    let unusable = Some("the credentials do not fit this store");
    assert_eq!(client(bucket).err().as_deref(), unusable);
    assert_eq!(check(&config, 6).err().as_deref(), unusable);
    let mut container = azure(&[]);
    let Storage::Azure(bucket) = &mut container.storage else {
        panic!("azure");
    };
    bucket.credentials = Credentials::Instance;
    assert_eq!(azure_client(bucket).err().as_deref(), unusable);
}

#[test]
fn an_endpoint_the_client_refuses_is_reported_without_it() {
    with_minio(|| {
        let mut config = config(&[("STORAGE_BUCKET", "check-proxy")]);
        let Storage::S3(bucket) = &mut config.storage else {
            panic!("s3");
        };
        bucket.endpoint = Some("http://8.8.8.8".into());
        assert_eq!(
            client(bucket).err().as_deref(),
            Some("STORAGE_ENDPOINT cannot be used")
        );
    });
}

/// A bucket's configuration that needs no store to be running.
fn offline(more: &[(&str, &str)]) -> Config {
    let mut values: HashMap<String, String> = [
        ("DB_NAME", "wordpress"),
        ("DB_USER", "wp"),
        ("STORAGE", "s3"),
        ("STORAGE_BUCKET", "offline-bucket"),
        ("STORAGE_REGION", "us-east-1"),
        ("STORAGE_ACCESS_KEY_ID", "id"),
        ("STORAGE_SECRET_ACCESS_KEY", "secret"),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value.to_string()))
    .collect();
    values.extend(
        more.iter()
            .map(|(key, value)| (key.to_string(), value.to_string())),
    );
    hyscribe_config::from_map(&values).unwrap()
}

#[test]
fn the_uploads_are_the_folder_or_the_bucket() {
    let local = hyscribe_config::from_map(
        &[("DB_NAME", "wordpress"), ("DB_USER", "wp")]
            .into_iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect(),
    )
    .unwrap();
    let folder = uploads(&local, std::path::PathBuf::from("up")).unwrap();
    assert_eq!(folder.public_url(), None);
    let bucket = uploads(&offline(&[]), std::path::PathBuf::from("up")).unwrap();
    assert_eq!(bucket.public_url(), None);
    let public = offline(&[("STORAGE_PUBLIC_URL", "https://cdn.example.com")]);
    let public = uploads(&public, std::path::PathBuf::from("up")).unwrap();
    assert_eq!(
        public.public_url().as_deref(),
        Some(&b"https://cdn.example.com/uploads"[..])
    );
    // The host's role is asked for when a request needs it, not at the start.
    let role = [
        ("STORAGE_CREDENTIALS", "instance"),
        ("STORAGE_ACCESS_KEY_ID", ""),
        ("STORAGE_SECRET_ACCESS_KEY", ""),
    ];
    assert!(uploads(&offline(&role), std::path::PathBuf::from("up")).is_ok());
    assert!(uploads(&azure(&[]), std::path::PathBuf::from("up")).is_ok());
    let sas = [
        ("STORAGE_SECRET_ACCESS_KEY", ""),
        ("STORAGE_SESSION_TOKEN", "sv=2023-11-03&sig=x"),
    ];
    assert!(uploads(&azure(&sas), std::path::PathBuf::from("up")).is_ok());
    let identity = [
        ("STORAGE_CREDENTIALS", "instance"),
        ("STORAGE_SECRET_ACCESS_KEY", ""),
    ];
    assert!(uploads(&azure(&identity), std::path::PathBuf::from("up")).is_ok());
}

/// An Azure container's configuration that needs no store to be running.
fn azure(more: &[(&str, &str)]) -> Config {
    let mut values: HashMap<String, String> = [
        ("DB_NAME", "wordpress"),
        ("DB_USER", "wp"),
        ("STORAGE", "azure"),
        ("STORAGE_BUCKET", "offline-container"),
        ("STORAGE_ACCESS_KEY_ID", "myaccount"),
        (
            "STORAGE_SECRET_ACCESS_KEY",
            "YXp1cmUgdGVzdCBrZXkgMDEyMzQ1Njc4OWFiY2RlZg==",
        ),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value.to_string()))
    .collect();
    values.extend(
        more.iter()
            .map(|(key, value)| (key.to_string(), value.to_string())),
    );
    hyscribe_config::from_map(&values).unwrap()
}

#[test]
fn the_platforms_metadata_is_asked_at_its_own_address_only() {
    let _ = aws_role(None);
    let _ = aws_role(Some("/v2/credentials/x".into()));
    let mut config = azure(&[]);
    let Storage::Azure(bucket) = &mut config.storage else {
        panic!("azure");
    };
    bucket.endpoint = Some("http://8.8.8.8".into());
    assert_eq!(
        azure_client(bucket).err().as_deref(),
        Some("STORAGE_ENDPOINT cannot be used")
    );
}

#[test]
fn a_changed_public_url_is_noticed_once() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("cache").join("uploads-address");
    let local = hyscribe_config::from_map(
        &[("DB_NAME", "wordpress"), ("DB_USER", "wp")]
            .into_iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect(),
    )
    .unwrap();
    // Nothing was kept and nothing is used: no change.
    assert!(!address_changed(&local, &marker));
    let cdn = offline(&[("STORAGE_PUBLIC_URL", "https://cdn.example.com")]);
    assert!(address_changed(&cdn, &marker));
    assert!(!address_changed(&cdn, &marker));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode();
        assert_eq!(mode(&marker) & 0o777, 0o600);
        assert_eq!(mode(marker.parent().unwrap()) & 0o777, 0o700);
    }
    // A bucket served by HyScribe has no public URL, which is a change from one.
    assert!(address_changed(&offline(&[]), &marker));
    assert!(address_changed(&cdn, &marker));
    assert!(address_changed(&local, &marker));
    // A marker that cannot be written is told, and the change still counts.
    std::fs::write(dir.path().join("file"), b"x").unwrap();
    assert!(address_changed(
        &cdn,
        &dir.path().join("file").join("marker")
    ));
}

#[test]
fn push_pull_and_verify_run_over_a_real_bucket() {
    use crate::StorageCommand::{Check, Pull, Push, Verify};
    with_minio(|| {
        let config = bucket("sync-bucket");
        let dir = tempfile::tempdir().unwrap();
        let (dir, text) = (dir.path(), |reply: Result<Reply, String>| reply.unwrap());
        std::fs::create_dir_all(dir.join("2026/12")).unwrap();
        std::fs::write(dir.join("2026/12/a.txt"), b"hello").unwrap();
        std::fs::write(dir.join("b.txt"), b"world").unwrap();
        let sync = |command| run(&config, dir, &command, 9);
        let dry = text(sync(Push {
            dry_run: true,
            delete_local: false,
            jobs: 2,
        }));
        assert!(dry.text.contains("2 put") && dry.code == 0, "{}", dry.text);
        let verify = text(sync(Verify { jobs: 2 }));
        assert_eq!(verify.code, 1, "{}", verify.text);
        assert!(verify.text.contains("only local: b.txt"));
        let push = text(sync(Push {
            dry_run: false,
            delete_local: false,
            jobs: 2,
        }));
        assert_eq!(push.code, 0, "{}", push.text);
        assert_eq!(text(sync(Verify { jobs: 2 })).code, 0);
        let moved = text(sync(Push {
            dry_run: false,
            delete_local: true,
            jobs: 2,
        }));
        assert_eq!(moved.code, 0, "{}", moved.text);
        assert!(!dir.join("b.txt").exists());
        let pull = text(sync(Pull {
            dry_run: false,
            jobs: 2,
        }));
        assert_eq!(pull.code, 0, "{}", pull.text);
        assert_eq!(std::fs::read(dir.join("2026/12/a.txt")).unwrap(), b"hello");
        assert_eq!(std::fs::read(dir.join("b.txt")).unwrap(), b"world");
        assert_eq!(text(sync(Verify { jobs: 2 })).code, 0);
        assert!(text(sync(Check)).text.contains("The store works."));
    });
}

#[test]
fn a_local_site_has_no_bucket_to_sync_with() {
    use crate::StorageCommand::{Check, Pull};
    let local = hyscribe_config::from_map(
        &[("DB_NAME", "wordpress"), ("DB_USER", "wp")]
            .into_iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect(),
    )
    .unwrap();
    let dir = std::path::Path::new("up");
    let pull = run(
        &local,
        dir,
        &Pull {
            dry_run: false,
            jobs: 1,
        },
        1,
    );
    assert_eq!(
        pull.err().as_deref(),
        Some("STORAGE is local: there is no bucket to sync with")
    );
    assert!(
        run(&local, dir, &Check, 1)
            .unwrap()
            .text
            .starts_with("STORAGE is local")
    );
}

#[test]
fn the_start_log_says_where_the_uploads_are() {
    assert_eq!(
        summary(
            &hyscribe_config::from_map(&HashMap::from([
                ("DB_NAME".into(), "wordpress".into()),
                ("DB_USER".into(), "wp".into()),
            ]))
            .unwrap()
        ),
        "in the uploads folder"
    );
    assert_eq!(
        summary(&offline(&[])),
        "in s3 bucket offline-bucket/uploads, proxy mode"
    );
    let public = offline(&[
        ("STORAGE_PUBLIC_URL", "https://cdn.example.com"),
        ("STORAGE_PREFIX", "a/b"),
    ]);
    assert_eq!(
        summary(&public),
        "in s3 bucket offline-bucket/a/b, public URL mode"
    );
    let plain = offline(&[
        ("STORAGE_ENDPOINT", "http://127.0.0.1:9000"),
        ("STORAGE_ALLOW_PRIVATE_ENDPOINT", "yes"),
    ]);
    assert_eq!(
        summary(&plain),
        "in s3 bucket offline-bucket/uploads, proxy mode, plain http to the store"
    );
    let tls = offline(&[("STORAGE_ENDPOINT", "https://s3.example.com")]);
    assert!(!summary(&tls).contains("plain"));
    assert_eq!(
        summary(&azure(&[])),
        "in azure container offline-container/uploads, proxy mode"
    );
}

#[test]
fn a_store_whose_address_cannot_be_used_is_named_by_every_way_in() {
    let mut config = azure(&[]);
    let Storage::Azure(bucket) = &mut config.storage else {
        panic!("azure");
    };
    bucket.endpoint = Some("http://8.8.8.8".into());
    let wrong = Some("STORAGE_ENDPOINT cannot be used");
    assert_eq!(objects(&config.storage).err().as_deref(), wrong);
    assert_eq!(uploads(&config, "uploads".into()).err().as_deref(), wrong);
    let check = crate::StorageCommand::Check;
    let ran = run(&config, std::path::Path::new("uploads"), &check, 1);
    assert_eq!(ran.err().as_deref(), wrong);
}

/// A container of Azurite of its own, made as an operator would.
fn container(name: &str) -> Config {
    let _ = hyscribe_storage::minio::container(name);
    let values: HashMap<String, String> = [
        ("DB_NAME", "wordpress"),
        ("DB_USER", "wp"),
        ("STORAGE", "azure"),
        ("STORAGE_BUCKET", name),
        ("STORAGE_ACCESS_KEY_ID", AZURE_ACCOUNT),
        ("STORAGE_SECRET_ACCESS_KEY", AZURE_KEY),
        ("STORAGE_ENDPOINT", &azurite_url()),
        ("STORAGE_ALLOW_PRIVATE_ENDPOINT", "yes"),
        ("STORAGE_PATH_STYLE", "yes"),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value.to_string()))
    .collect();
    hyscribe_config::from_map(&values).unwrap()
}

#[test]
fn a_working_container_passes_and_a_missing_bucket_stops_a_sync() {
    with_azurite(|| {
        let reply = check(&container("check-azure"), 5).unwrap();
        assert_eq!(reply.code, 0, "{}", reply.text);
        assert!(
            reply
                .text
                .starts_with("STORAGE is azure: container check-azure")
        );
    });
    with_minio(|| {
        // A bucket that is not there cannot be listed, so no sync starts.
        let config = config(&[("STORAGE_BUCKET", "never-made")]);
        let dir = tempfile::tempdir().unwrap();
        let verify = crate::StorageCommand::Verify { jobs: 1 };
        let stopped = run(&config, dir.path(), &verify, 6);
        assert!(stopped.is_err());
    });
}

#[test]
fn the_page_cache_is_emptied_when_the_uploads_address_moves() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("cache").join("uploads-address");
    let cache =
        hyscribe_http::PageCache::open(&dir.path().join("pages"), "http://x", 60, 1 << 20).unwrap();
    let local = hyscribe_config::from_map(
        &[("DB_NAME", "wordpress"), ("DB_USER", "wp")]
            .into_iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect(),
    )
    .unwrap();
    // Nothing moved and no cache: nothing to do, and the cache may be missing.
    purge_if_moved(&local, &marker, Some(&cache));
    purge_if_moved(&local, &marker, None);
    let cdn = offline(&[("STORAGE_PUBLIC_URL", "https://cdn.example.com")]);
    purge_if_moved(&cdn, &marker, Some(&cache));
    purge_if_moved(&cdn, &marker, None);
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        "https://cdn.example.com"
    );
}
