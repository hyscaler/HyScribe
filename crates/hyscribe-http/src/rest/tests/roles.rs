// SPDX-License-Identifier: AGPL-3.0-or-later

//! Goldens of `reference/rest/golden.sh` replayed over HTTP as each role.

use hyscribe_testkit::RestCase;
use sha2::{Digest, Sha256};

use super::packages::difference;
use super::writes::{logout_masked, now_masked, saves, saves_conn};
use super::*;

/// `ours` as PHP prints it: its admin, generator, and the RSD link HyScribe leaves
/// out as it has no XML-RPC.
fn as_php(ours: &str) -> String {
    let generator = format!("content=\\\"HyScribe {}\\\"", env!("CARGO_PKG_VERSION"));
    let generated = "<meta name=\\\"generator\\\"";
    let rsd = "<link rel=\\\"EditURI\\\" type=\\\"application\\/rsd+xml\\\" title=\\\"RSD\\\" href=\\\"http:\\/\\/127.0.0.1:8081\\/xmlrpc.php?rsd\\\" \\/>\\n";
    ours.replace(&generator, "content=\\\"WordPress 7.2\\\"")
        .replace("\\/hs-admin\\/", "\\/wp-admin\\/")
        .replace("\\/hs-login", "\\/wp-login.php")
        .replace(generated, &format!("{rsd}{generated}"))
}

pub(super) type Answer = (u16, Vec<String>, String);

/// How `case` is answered differently from PHP, if it is.
pub(super) fn differs(case: &RestCase, (status, headers, body): Answer) -> Option<String> {
    let sent = String::from_utf8_lossy(&case.sent);
    let what = format!("{} {} {} {sent}", case.who, case.method, case.target);
    let mut php = case.headers.clone();
    php.sort();
    if status != case.status || headers != php {
        let wanted = case.status;
        return Some(format!("{what}: {status} {headers:?} for {wanted} {php:?}"));
    }
    let ours = logout_masked(&as_php(&body));
    let shown = match case.flag("hash") {
        true => {
            let digest = Sha256::digest(&ours);
            digest.iter().map(|byte| format!("{byte:02x}")).collect()
        }
        false => ours,
    };
    let php = String::from_utf8_lossy(&case.body);
    (shown != php).then(|| difference(&what, &shown, &php))
}

/// Every one of `cases` over HTTP as each role, `restore` run after each
/// that writes.
pub(crate) async fn replay(site: &Arc<Site>, cases: &[RestCase], restore: &'static str) {
    let mut logins = Vec::new();
    for (who, login, id) in [
        ("administrator", "admin", 1),
        ("editor", "editor", 701),
        ("author", "author", 702),
        ("contributor", "contributor", 703),
        ("subscriber", "subscriber", 704),
    ] {
        let (cookie, nonce) = log_in_as(site, login, id).await;
        let masks = sent_nonces(site, id, &cookie, &nonce).await;
        logins.push((who, cookie, nonce, masks));
    }
    let mut differ = Vec::new();
    for case in cases {
        let mut request = axum::http::Request::builder()
            .method(case.method.as_str())
            .uri(case.target.as_str())
            .header(header::HOST, "127.0.0.1:8081");
        let login = logins.iter().find(|(who, ..)| *who == case.who);
        let mut masks = &Vec::new();
        if let Some((_, cookie, nonce, own)) = login {
            request = request
                .header(header::COOKIE, cookie)
                .header("x-wp-nonce", nonce);
            masks = own;
        }
        if case.flag("json") {
            request = request.header(header::CONTENT_TYPE, "application/json");
        }
        let sent = String::from_utf8_lossy(&case.sent);
        let start = now();
        let request = request.body(Body::from(sent.into_owned())).unwrap();
        // The extensions run behind it.
        let live = crate::live(Arc::clone(site));
        let response = live.oneshot(request).await.unwrap();
        let status = response.status().as_u16();
        let headers = kept(response.headers(), masks);
        let mut body = body(response).await;
        if case.flag("restore") {
            body = now_masked(&body, (start, now()));
            if !restore.is_empty() {
                let mut conn = saves_conn().await;
                sqlx::raw_sql(restore).execute(&mut conn).await.unwrap();
                hyscribe_db::cache::flush(&saves());
            }
        }
        differ.extend(differs(case, (status, headers, body)));
    }
    assert!(differ.is_empty(), "{}\n{}", differ.len(), differ.join("\n"));
}
