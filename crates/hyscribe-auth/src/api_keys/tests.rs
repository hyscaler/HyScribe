// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

fn pairs(list: &[(&str, &str)]) -> Vec<(Key, Value)> {
    let pair = |(key, value): &(&str, &str)| {
        let key = Key::from_php_string(key.as_bytes().to_vec());
        (key, Value::String(value.as_bytes().to_vec()))
    };
    list.iter().map(pair).collect()
}

const NOW: i64 = 1_000_000_000;

fn asked<'a>(get: &'a [(Key, Value)], post: &'a [(Key, Value)]) -> Asked<'a> {
    Asked {
        https: false,
        method: "get",
        path: b"/wp-json/wc/v3/x",
        home: "http://example.test",
        get,
        post,
        authorization: None,
        now: NOW,
    }
}

/// What `asked` comes to over the row of `ck_1`, its ID 1, and the keys
/// `lookup` is asked for.
fn run(asked: &Asked, nonces: &[u8]) -> (Verdict<u64>, Vec<Vec<u8>>) {
    let mut keys = Vec::new();
    let mut lookup = |key: &[u8]| {
        keys.push(key.to_vec());
        let row = Row {
            consumer_secret: b"cs_1".to_vec(),
            nonces: nonces.to_vec(),
        };
        (key == b"ck_1").then_some((row, 1))
    };
    let verdict = authenticate(asked, &mut lookup);
    (verdict, keys)
}

fn refused(message: &str) -> Verdict<u64> {
    Verdict::Refused(ERROR, message.into())
}

/// `hash_hmac( 'sha256', $key, 'wc-api' )`.
#[test]
fn keys_are_kept_hashed() {
    assert_eq!(
        wc_api_hash(b"ck_1"),
        "6c6d5ad81a64c895b319eac1e49e208d57d046bb276b11c1db601bfbb9f9fd95"
    );
}

/// HTTP Basic, over HTTPS only: the query string's key first, slashed as
/// WordPress leaves it.
#[test]
fn basic_authentication_over_https() {
    let none = Vec::new();
    let mut ask = asked(&none, &none);
    ask.authorization = Some(b"Basic Y2tfMTpjc18x");
    assert_eq!(run(&ask, b""), (Verdict::Absent, Vec::new()));
    ask.https = true;
    assert_eq!(
        run(&ask, b""),
        (Verdict::Key(1, None), vec![b"ck_1".to_vec()])
    );
    ask.authorization = Some(b"basic Y2tfMTp4");
    let wrong = refused("Consumer secret is invalid.");
    assert_eq!(run(&ask, b""), (wrong, vec![b"ck_1".to_vec()]));
    // A NUL ends each; no colon is no user.
    ask.authorization = Some(b"Basic Y2tfMQBhOmNzXzEAYg==");
    assert_eq!(run(&ask, b"").0, Verdict::Key(1, None));
    ask.authorization = Some(b"Basic Y2tfMQ==");
    assert_eq!(run(&ask, b""), (Verdict::Absent, Vec::new()));
    // Neither an empty password nor a `0` is one.
    for half in ["Basic Y2tfMTo=", "Basic Y2tfMTow", "Basic OmNzXzE="] {
        ask.authorization = Some(half.as_bytes());
        assert_eq!(run(&ask, b""), (Verdict::Absent, Vec::new()), "{half}");
    }
    ask.authorization = Some(b"Bearer x");
    assert_eq!(run(&ask, b""), (Verdict::Absent, Vec::new()));
    let get = pairs(&[("consumer_key", "o'k"), ("consumer_secret", "cs_1")]);
    ask.get = &get;
    ask.authorization = Some(b"Basic Y2tfMTpjc18x");
    assert_eq!(run(&ask, b""), (Verdict::Absent, vec![b"o\\'k".to_vec()]));
    let get = pairs(&[("consumer_key", "ck_1"), ("consumer_secret", "0")]);
    ask.get = &get;
    assert_eq!(run(&ask, b"").1, vec![b"ck_1".to_vec()]);
    let get = pairs(&[("consumer_key", "ck_1"), ("consumer_secret", "cs_1")]);
    ask.get = &get;
    ask.authorization = None;
    assert_eq!(run(&ask, b"").0, Verdict::Key(1, None));
    let get = pairs(&[("consumer_key", "0"), ("consumer_secret", "cs_1")]);
    ask.get = &get;
    assert_eq!(run(&ask, b""), (Verdict::Absent, Vec::new()));
}

/// The parameters of a signed request, its signature last.
fn signed(method: &str, signature: &str) -> Vec<(Key, Value)> {
    pairs(&[
        ("a", "b c"),
        ("oauth_consumer_key", "ck_1"),
        ("oauth_nonce", "n1"),
        ("oauth_signature_method", method),
        ("oauth_timestamp", "1000000000"),
        ("oauth_signature", signature),
    ])
}

const SHA1: &str = "ojS1i+hgB/bdyTomA6qBp4MX0zY=";

/// One-legged OAuth 1.0a: the signature of the method, URL and sorted
/// parameters, and the nonce kept.
#[test]
fn oauth_signatures_are_checked() {
    let none = Vec::new();
    let get = signed("HMAC-SHA1", SHA1);
    let ask = asked(&get, &none);
    let kept = b"a:1:{i:1000000000;s:2:\"n1\";}".to_vec();
    assert_eq!(
        run(&ask, b""),
        (Verdict::Key(1, Some(kept.clone())), vec![b"ck_1".to_vec()])
    );
    let used = refused("Invalid nonce - nonce has already been used.");
    assert_eq!(run(&ask, &kept).0, used);
    // A space is a plus, as a query string gives it.
    let get = signed("HMAC-SHA1", "ojS1i hgB/bdyTomA6qBp4MX0zY=");
    assert_eq!(run(&asked(&get, &none), b"").0, Verdict::Key(1, Some(kept)));
    // A quote is signed as it was sent, without WordPress's slash.
    let mut get = signed("HMAC-SHA1", "R9Gi/ibTdZ94bsupovdutNgex24=");
    get[0].1 = pairs(&[("a", "O'Neil")])[0].1.clone();
    assert_eq!(
        run(&asked(&get, &none), b"").0,
        Verdict::Key(1, Some(b"a:1:{i:1000000000;s:2:\"n1\";}".to_vec()))
    );
    let get = signed("HMAC-SHA1", "x");
    let wrong = refused("Invalid signature - provided signature does not match.");
    assert_eq!(run(&asked(&get, &none), b"").0, wrong);
    let mut get = signed("HMAC-SHA1", SHA1);
    get[5].1 = Value::Array(pairs(&[("0", SHA1)]));
    let wrong = refused("Invalid signature - provided signature does not match.");
    assert_eq!(run(&asked(&get, &none), b"").0, wrong);
    let get = signed("PLAINTEXT", SHA1);
    let method = refused("Invalid signature - signature method is invalid.");
    assert_eq!(run(&asked(&get, &none), b"").0, method);
    let mut get = signed("HMAC-SHA1", SHA1);
    get[1].1 = Value::String(b"ck_2".to_vec());
    let unknown = refused("Consumer key is invalid.");
    assert_eq!(
        run(&asked(&get, &none), b""),
        (unknown, vec![b"ck_2".to_vec()])
    );
}

/// The header's parameters, quoted or not, over the body's, over HTTPS
/// and under a home URL's path, signed with SHA-256.
#[test]
fn oauth_headers_are_read() {
    let none = Vec::new();
    let post = pairs(&[("a", "b c"), ("oauth_nonce", "other")]);
    let mut ask = asked(&none, &post);
    ask.https = true;
    ask.method = "POST";
    ask.home = "http://example.test/blog";
    ask.path = b"/blog/wp-json/wc/v3/x";
    let header = b"  OAuth oauth_consumer_key=\"ck_1\", oauth_nonce=n1,oauth_signature=\"q4lTG0rprekWRJX5LGjbdg%2B3STzUWXVNwZt5H7JPA4I%3D\", oauth_signature_method=\"HMAC-SHA256\", oauth_timestamp=\"1000000000\", realm=\"x\"";
    ask.authorization = Some(header);
    let kept = b"a:1:{i:1000000000;s:2:\"n1\";}".to_vec();
    assert_eq!(run(&ask, b"").0, Verdict::Key(1, Some(kept)));
    // Another scheme's header gives none.
    ask.authorization = Some(b"Bearer oauth_nonce=n1");
    let missing = Verdict::Refused(
        "woocommerce_rest_authentication_missing_parameter",
        "Missing OAuth parameters oauth_consumer_key, oauth_timestamp, oauth_signature, oauth_signature_method".into(),
    );
    assert_eq!(run(&ask, b"").0, missing);
    let get = pairs(&[
        ("oauth_consumer_key", "ck_1"),
        ("oauth_timestamp", "1"),
        ("oauth_signature", "x"),
        ("oauth_signature_method", "0"),
    ]);
    let one = Verdict::Refused(
        "woocommerce_rest_authentication_missing_parameter",
        "Missing OAuth parameter oauth_signature_method".into(),
    );
    assert_eq!(run(&asked(&get, &post), b"").0, one);
}

/// `parse_header()`'s pattern: a quoted value past an optional colon, one
/// up to a comma without its closing quote, the last of a name, and an
/// empty or `0` quoted value as none.
#[test]
fn header_parameters_as_the_pattern_finds_them() {
    assert_eq!(
        oauth_pair(b"oauth_a=:\"x%20y\",next"),
        Some((
            b"oauth_a".as_slice(),
            b"x%20y".as_slice(),
            b",next".as_slice(),
        )),
    );
    let header = b"OAuth oauth_a=:\"x%20y\",oauth_b=\"open, oauth_c=\"\",oauth_d=\"0\",oauth_e x,oauth_f=1,oauth_f=2,oauth_g-h=:3";
    let expected = [
        ("oauth_a", "x y"),
        ("oauth_b", "open, oauth_c="),
        ("oauth_d", ""),
        ("oauth_f", "2"),
        ("oauth_g-h", ":3"),
    ];
    assert_eq!(parse_header(header), pairs(&expected));
    assert_eq!(
        parse_header(b"OAuth oauth_a=x,"),
        pairs(&[("oauth_a", "x")])
    );
    assert_eq!(parse_header(b"OAuth oauth_"), []);
}

/// The URL signed is the home URL's with the path past its own.
#[test]
fn the_url_signed_is_the_home_url_s() {
    let none = Vec::new();
    let url = |home: &str, path: &[u8]| {
        let ask = Asked {
            home,
            path,
            form: None,
            ..asked(&none, &none)
        };
        String::from_utf8(base_uri(&ask)).unwrap()
    };
    assert_eq!(url("https://a.test", b"/x//y"), "http://a.test/x//y");
    assert_eq!(url("https://a.test/b", b"/b/x"), "http://a.test/b/x");
    assert_eq!(url("https://a.test/b", b"/c"), "http://a.test/b/c");
    assert_eq!(url("https://a.test", b"/"), "http://a.test");
    assert_eq!(url("https://a.test", b"/0"), "http://a.test");
    assert_eq!(url("https://a.test", b"///"), "http://a.test/");
    assert_eq!(url("a.test", b"/x"), "http://a.test/x");
}

/// Timestamps within 15 minutes of now, compared as PHP compares them, and
/// the nonces kept: one more at a timestamp held, those expired dropped.
#[test]
fn timestamps_and_nonces() {
    let row = Row::default();
    let at = |stamp: &str| Value::String(stamp.as_bytes().to_vec());
    let nonce = Value::String(b"n".to_vec());
    let check =
        |row: &Row, stamp: &Value| check_timestamp_and_nonce(row, Some(stamp), Some(&nonce), NOW);
    let late = Err("Invalid timestamp.");
    assert_eq!(check(&row, &at("999999099")), late);
    assert_eq!(check(&row, &at("1000000901")), late);
    assert_eq!(check(&row, &at("abc")), late);
    assert_eq!(check(&row, &Value::Array(Vec::new())), late);
    assert!(check(&row, &at("999999100")).is_ok());
    assert!(check(&row, &at(" 1000000900")).is_ok());
    // As text where it is not a number: past the first bound, before the last.
    let odd = at("1797902z");
    assert!(check_timestamp_and_nonce(&row, Some(&odd), Some(&nonce), 1_797_902_604).is_ok());
    let held = Row {
        nonces: b"a:4:{i:1000000000;s:1:\"m\";i:999999000;s:1:\"x\";s:1:\"k\";s:1:\"y\";i:1000000001;a:2:{i:3;s:1:\"p\";s:1:\"q\";s:1:\"r\";}}".to_vec(),
        ..Row::default()
    };
    assert_eq!(
        check(&held, &at("1000000001")),
        Ok(b"a:2:{i:1000000000;s:1:\"m\";i:1000000001;a:3:{i:3;s:1:\"p\";s:1:\"q\";s:1:\"r\";i:4;s:1:\"n\";}}".to_vec())
    );
    assert_eq!(
        check(&held, &at("1000000000")),
        Ok(b"a:2:{i:1000000000;a:2:{i:0;s:1:\"m\";i:1;s:1:\"n\";}i:1000000001;a:2:{i:3;s:1:\"p\";s:1:\"q\";s:1:\"r\";}}".to_vec())
    );
    let used = Err("Invalid nonce - nonce has already been used.");
    let seen = Row {
        nonces: b"a:1:{i:5;a:1:{i:0;s:1:\"n\";}}".to_vec(),
        ..Row::default()
    };
    assert_eq!(check(&seen, &at("1000000000")), used);
    let array = Value::Array(Vec::new());
    assert_eq!(
        check_timestamp_and_nonce(&row, Some(&at("1000000000")), Some(&array), NOW),
        used
    );
    // A string key that is not an integer.
    assert_eq!(
        check(&row, &at("1000000000.5")),
        Ok(b"a:1:{s:12:\"1000000000.5\";s:1:\"n\";}".to_vec())
    );
}

/// Nested parameters are signed as `key%5Bnested%5D`, the nested keys
/// as they are, and under a key `0` without it.
#[test]
fn parameters_are_normalized() {
    let nested = Value::Array(pairs(&[("x y", "1"), ("0", "2")]));
    let params = vec![
        (Key::String(b"a b".to_vec()), nested),
        (Key::Int(0), Value::Array(pairs(&[("k", "~")]))),
    ];
    let joined = join_with_equals_sign(&normalize(params), Vec::new(), b"");
    let joined: Vec<String> = joined
        .into_iter()
        .map(|part| String::from_utf8_lossy(&part).into_owned())
        .collect();
    assert_eq!(
        joined,
        [
            "a%2520b%255Bx%20y%255D%3D1",
            "a%2520b%255B0%255D%3D2",
            "k%3D~"
        ]
    );
}

/// The routes keys reach: WooCommerce's namespaces but its Store API.
#[test]
fn routes_in_scope() {
    let home = "https://example.test/Blog/";
    assert_eq!(
        uri_route(b"/blog/index.php/wp-json/wc/v3/x/", &[], home),
        b"wc/v3/x"
    );
    assert_eq!(uri_route(b"/blog/other/wc/v3", &[], home), b"");
    assert_eq!(request_path(b"/shop/wc/v3", home), b"shop/wc/v3");
    let get = pairs(&[("rest_route", "/wc-test/v1/")]);
    assert_eq!(uri_route(b"/", &get, home), b"wc-test/v1");
    let get = vec![(
        Key::String(b"rest_route".to_vec()),
        Value::Array(Vec::new()),
    )];
    assert_eq!(
        uri_route(b"/wp-json/wc/v3", &get, "http://example.test"),
        b""
    );
    assert!(applies(b"wc/v3/x", b"wp/v2/posts"));
    assert!(applies(b"", b"wc-test/v1"));
    assert!(!applies(b"wp/v2", b"WC/v3"));
    assert!(!applies(b"wc/v3", b"WC%2Fstore/cart"));
    assert!(!applies(b"wc/store", b"wc/v3"));
    assert!(in_scope(b"wc/v3/x", b"wc-x"));
    assert!(!in_scope(b"wc/v3/x", b"wc/store/v1"));
    assert!(!in_scope(b"wc/v3/x", b"wp/v2/users"));
    assert!(in_scope(b"wp/v2/users", b"wp/v2/users"));
    assert!(in_scope(b"wp%2Fv2/x/", b"wp/v2/x"));
    assert!(records_access(b"/blog/wp-json/wc/v3/x", home, b"/wc/v3/x"));
    assert!(records_access(
        b"/wc/v3/x",
        "http://example.test",
        b"/wc/v3/x/"
    ));
    assert!(!records_access(b"/", "http://example.test", b"/wc/v3/x"));
}
