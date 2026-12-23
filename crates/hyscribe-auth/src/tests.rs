// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use hyscribe_testkit::unhex;

const GOLDEN: &str = include_str!("../tests/golden/passwords.tsv");

/// Formats `crypt()` knows and this port does not.
fn unported(hash: &[u8]) -> bool {
    [&b"$1$"[..], b"$6$", b"$argon2"]
        .iter()
        .any(|p| hash.starts_with(p))
}

/// Every case of `reference/auth/golden.php`.
#[test]
fn passwords_match_php() {
    let mut counts = [0; 5];
    for line in GOLDEN.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields[..] {
            ["crypt", key, setting, out] => {
                counts[0] += 1;
                let ours = crypt(&unhex(key), setting.as_bytes());
                assert_eq!(ours.as_deref().unwrap_or("*0"), out, "{line}");
            }
            ["check", password, hash, expected] => {
                let hash = unhex(hash);
                if unported(&hash) {
                    counts[4] += 1;
                    assert!(!check_password(&unhex(password), &hash), "{line}");
                    continue;
                }
                counts[1] += 1;
                assert_eq!(
                    check_password(&unhex(password), &hash),
                    expected == "1",
                    "{line}"
                );
            }
            ["hash", password, hash, expected] => {
                counts[2] += 1;
                let password = unhex(password);
                assert_eq!(
                    check_password(&password, hash.as_bytes()),
                    expected == "1",
                    "{line}"
                );
                assert!(!password_needs_rehash(hash.as_bytes()));
                // The same salt gives the same hash.
                let salt = decode_salt(&hash.as_bytes()[10..32]).unwrap();
                assert_eq!(hash_with_salt(&password, salt), hash, "{line}");
            }
            ["rehash", hash, expected] => {
                counts[3] += 1;
                assert_eq!(
                    password_needs_rehash(&unhex(hash)),
                    expected == "1",
                    "{line}"
                );
            }
            _ => panic!("{line}"),
        }
    }
    assert_eq!(counts, [1275, 413, 26, 18, 81]);
}

#[test]
fn hashes_are_salted_at_random() {
    let first = hash_password(b"secret").unwrap();
    let second = hash_password(b"secret").unwrap();
    assert_ne!(first, second);
    assert!(first.starts_with("$wp$2y$12$"), "{first}");
    assert!(check_password(b"secret", first.as_bytes()));
    assert_eq!(hash_password(&[b'p'; 4097]).unwrap(), "*");
    assert_eq!(hash_password(&[b'p'; 4096]).unwrap().len(), 63);
    assert!(hash_from(b"x", Err(io::Error::other("no"))).is_err());
}

/// Every case of `reference/auth/salt-golden.php`: salts, and nonces made,
/// then checked at their tick, the next one and the one after.
#[test]
fn salts_and_nonces_match_php() {
    use hyscribe_phpser::json_decode;
    let golden = include_str!("../tests/golden/salt.tsv");
    let constants = |hex: &str| -> Vec<(String, Vec<u8>)> {
        let constants = json_decode(&unhex(hex)).unwrap();
        let entries = constants.as_array().unwrap_or_default();
        entries
            .iter()
            .map(|(k, v)| {
                (
                    String::from_utf8(k.to_php_string()).unwrap(),
                    v.to_php_string(),
                )
            })
            .collect()
    };
    fn borrowed(owned: &[(String, Vec<u8>)]) -> Vec<(&str, &[u8])> {
        owned
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_slice()))
            .collect()
    }
    // The constants every nonce and cookie case signs with.
    let golden_constants = golden
        .lines()
        .find(|line| line.starts_with("nonce\t"))
        .and_then(|line| line.split('\t').nth(1))
        .unwrap()
        .to_string();
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f[0] == "cookie" {
            let owned = constants(&golden_constants);
            let salt = wp_salt(f[1], &borrowed(&owned), |_| None).unwrap();
            let (login, pass, token) = (unhex(f[2]), unhex(f[3]), unhex(f[5]));
            let expiration: i64 = f[4].parse().unwrap();
            let cookie = cookie::generate_auth_cookie(&login, &pass, expiration, &token, &salt);
            assert_eq!(cookie, unhex(f[6]), "{line}");
            let parsed = cookie::parse_auth_cookie(&cookie);
            let valid = |now, post| {
                parsed
                    .as_ref()
                    .is_some_and(|c| c.is_valid(&pass, &salt, now, post))
            };
            // A login or token holding `|` splits into more than four parts.
            let plain = !login.contains(&b'|') && !token.contains(&b'|');
            assert_eq!(valid(expiration, false), plain, "{line}");
            assert!(!valid(expiration + 1, false));
            assert_eq!(valid(expiration + 3_600, true), plain);
            assert!(!valid(expiration + 3_601, true));
            assert!(!parsed.is_some_and(|c| c.is_valid(b"other hash", &salt, expiration, false)));
            continue;
        }
        if f[0] == "plugin" {
            let owned = constants(f[2]);
            let options = json_decode(&unhex(f[3])).unwrap();
            // The host stores a new key where neither the constant nor the
            // option is usable.
            let stored = options.get_str("secret_key").filter(|key| !key.is_empty());
            let key = secret_key(&borrowed(&owned))
                .map(<[u8]>::to_vec)
                .or_else(|| stored.map(hyscribe_phpser::Value::to_php_string));
            let ours = key.and_then(|key| plugin_salt(&unhex(f[1]), &key));
            let php = (f[4] != "~").then(|| unhex(f[4]));
            assert_eq!(ours, php, "{line}");
            continue;
        }
        if f[0] == "salt" {
            let owned = constants(f[2]);
            let options = json_decode(&unhex(f[3])).unwrap();
            let ours = wp_salt(f[1], &borrowed(&owned), |name| {
                options
                    .get_str(name)
                    .map(hyscribe_phpser::Value::to_php_string)
            });
            let php = (f[4] != "~").then(|| unhex(f[4]));
            assert_eq!(ours, php, "{line}");
            continue;
        }
        let owned = constants(f[1]);
        let salt = wp_salt("nonce", &borrowed(&owned), |_| None).unwrap();
        let (user, token) = (f[2].parse::<u64>().unwrap(), unhex(f[3]));
        let action = String::from_utf8(unhex(f[4])).unwrap();
        let tick: i64 = f[5].parse().unwrap();
        assert_eq!(
            create_nonce(&salt, tick, &action, user, &token),
            f[6],
            "{line}"
        );
        let verify = |nonce: &[u8], tick| verify_nonce(nonce, &salt, tick, &action, user, &token);
        assert_eq!(verify(f[6].as_bytes(), tick), 1);
        assert_eq!(verify(f[6].as_bytes(), tick + 1), 2);
        assert_eq!(verify(f[6].as_bytes(), tick + 2), 0);
        assert_eq!(verify(b"", tick), 0);
        assert_eq!(verify(b"0", tick), 0);
    }
    assert_eq!(golden.lines().count(), 148);
}

/// Every case of `reference/auth/plugin-tokens-golden.php`: a token's HMAC
/// under `'@' . wp_salt()`, and a visitor's nonces made for the subject
/// `nonce_user_logged_out` answers for the actions of its prefix, the
/// user's ID for any other action and for a logged in user.
#[test]
fn plugin_tokens_match_php() {
    use hyscribe_phpser::json_decode;
    let golden = include_str!("../tests/golden/plugin-tokens.tsv");
    let entries = |hex: &str| -> Vec<(String, Vec<u8>)> {
        let decoded = json_decode(&unhex(hex)).unwrap();
        let entries = decoded.as_array().unwrap_or_default();
        let entry = |(k, v): &(hyscribe_phpser::Key, hyscribe_phpser::Value)| {
            (
                String::from_utf8(k.to_php_string()).unwrap(),
                v.to_php_string(),
            )
        };
        entries.iter().map(entry).collect()
    };
    let (mut hmacs, mut guests) = (0, 0);
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let owned = entries(f[1]);
        let constants: Vec<(&str, &[u8])> = owned
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_slice()))
            .collect();
        if f[0] == "hmac" {
            let options = entries(f[2]);
            let option = |name: &str| {
                let found = options.iter().find(|(key, _)| key == name);
                found.map(|(_, value)| value.clone())
            };
            let ours =
                wp_salt("auth", &constants, option).map(|salt| salt_hmac(&unhex(f[3]), &salt));
            let php = (f[4] != "~").then(|| unhex(f[4]));
            assert_eq!(ours, php, "{line}");
            hmacs += 1;
            continue;
        }
        let salt = wp_salt("nonce", &constants, |_| None).unwrap();
        let subject = String::from_utf8(unhex(f[2])).unwrap();
        let (user, token): (u64, _) = (f[3].parse().unwrap(), unhex(f[4]));
        let action = String::from_utf8(unhex(f[5])).unwrap();
        let tick: i64 = f[6].parse().unwrap();
        let ours = if user == 0 && action.starts_with("ext_guest") {
            create_nonce(&salt, tick, &action, &subject, &token)
        } else {
            create_nonce(&salt, tick, &action, user, &token)
        };
        assert_eq!(ours, f[7], "{line}");
        let verify =
            |nonce: &[u8]| verify_nonce(nonce, &salt, tick, &action, subject.as_str(), &token);
        assert_eq!(
            verify(f[7].as_bytes()) == 1,
            user == 0 && action.starts_with("ext_guest"),
            "{line}"
        );
        guests += 1;
    }
    assert_eq!((hmacs, guests), (25, 15));
}

/// A plugin's scheme never gives a salt of the login cookies or the nonces.
#[test]
fn core_schemes_have_no_plugin_salt() {
    for scheme in CORE_SCHEMES {
        assert_eq!(plugin_salt(scheme.as_bytes(), b"key"), None, "{scheme}");
    }
    assert_eq!(CORE_SCHEMES, ["auth", "secure_auth", "logged_in", "nonce"]);
    let salt = plugin_salt(b"auth_key", b"key").unwrap();
    assert_eq!(salt, b"keya8c89640a918c21945a9943cbd2dd7e5".to_vec());
}

/// `wp_generate_password( 64, true, true )`: 64 characters, the extra
/// special ones among them.
#[test]
fn keys_are_generated() {
    let chars = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!@#$%^&*()-_ []{}<>~`+=,.;:/?|";
    assert_eq!(chars.len(), 92);
    let keys: String = (0..20).map(|_| generate_key().unwrap()).collect();
    assert_eq!(keys.len(), 20 * 64);
    assert!(keys.chars().all(|c| chars.contains(c)));
    assert!(keys.contains(['|', '?', '`', '-']));
    assert_ne!(generate_key().unwrap(), generate_key().unwrap());
}

/// Ticks change every half day, at the second after each boundary.
#[test]
fn nonce_ticks_are_half_days() {
    assert_eq!(nonce_tick(0), 0);
    assert_eq!(nonce_tick(1), 1);
    assert_eq!(nonce_tick(43_200), 1);
    assert_eq!(nonce_tick(43_201), 2);
}

/// `wp_generate_password( 24 )` draws its characters, special ones among
/// them, from the kernel; without special characters, only letters and
/// digits.
#[test]
fn passwords_are_generated() {
    let password = generate_password(24, true).unwrap();
    assert_eq!(password.len(), 24);
    let chars = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!@#$%^&*()";
    assert!(password.chars().all(|c| chars.contains(c)));
    assert_ne!(password, generate_password(24, true).unwrap());
    let plain: String = (0..20)
        .map(|_| generate_password(8, false).unwrap())
        .collect();
    assert_eq!(plain.len(), 160);
    assert!(plain.chars().all(|c| c.is_ascii_alphanumeric()));
    assert!(plain.contains(|c: char| c.is_ascii_digit()));
}

/// A failing random source is the draw's error, and a draw past the last
/// whole multiple of the span is drawn again, from one source throughout.
#[test]
fn wp_rand_passes_a_failing_source_on() {
    let mode = std::cell::Cell::new(0);
    let mut source = |bytes: &mut [u8]| match mode.get() {
        0 => Err(io::Error::other("no entropy")),
        1 => {
            mode.set(2);
            bytes.fill(0xff);
            Ok(())
        }
        _ => {
            bytes.fill(0);
            Ok(())
        }
    };
    assert_eq!(
        drawn_between(&mut source, 1, 9).unwrap_err().to_string(),
        "no entropy"
    );
    mode.set(1);
    assert_eq!(drawn_between(&mut source, 1, 9).unwrap(), 1);
}

/// `wp_rand()` draws within its bounds, either way round, as `absint()`
/// gives the draw; one bound draws it.
#[test]
fn wp_rand_draws_within_its_bounds() {
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..400 {
        let drawn = wp_rand(7, 3).unwrap();
        assert!((3..=7).contains(&drawn), "{drawn}");
        seen.insert(drawn);
    }
    assert_eq!(seen.len(), 5);
    assert_eq!(wp_rand(-4, -4).unwrap(), 4);
    assert!(wp_rand(i64::MIN, i64::MAX).unwrap() >= 0);
    // Half the draws of a span of 2^63 fall past the last whole multiple and
    // are drawn again: 64 of them all come back inside it.
    for _ in 0..64 {
        assert!(wp_rand(0, i64::MAX).unwrap() >= 0);
    }
}

/// The characters of `text`, each once, sorted.
fn seen(text: &str) -> String {
    let chars: std::collections::BTreeSet<char> = text.chars().collect();
    chars.into_iter().collect()
}

/// Every line of `reference/random-values/golden.php`: what PHP's passwords,
/// `wp_rand()` and UUIDs draw from, drawn as many times here.
#[test]
fn random_values_match_php() {
    let golden = include_str!("../tests/golden/random.tsv");
    let mut ours = String::new();
    for (special, extra) in [(false, false), (true, false), (false, true), (true, true)] {
        for length in [0, 12, 20_000] {
            let password = wp_generate_password(length, special, extra).unwrap();
            let shown: String = match length {
                20_000 => seen(&password)
                    .bytes()
                    .map(|b| format!("{b:02x}"))
                    .collect(),
                _ => "-".into(),
            };
            let flags = (u8::from(special), u8::from(extra));
            ours += &format!(
                "password\t{}\t{}\t{}\t{shown}\n",
                flags.0,
                flags.1,
                password.len()
            );
        }
    }
    for (min, max) in [(0, 0), (5, 5), (3, 1), (-5, -3), (-2, 2), (0, 9)] {
        let drawn: Vec<i64> = (0..2000).map(|_| wp_rand(min, max).unwrap()).collect();
        let (low, high) = (drawn.iter().min().unwrap(), drawn.iter().max().unwrap());
        ours += &format!("rand\t{min}\t{max}\t{low}\t{high}\n");
    }
    let uuids: Vec<String> = (0..4000).map(|_| wp_generate_uuid4().unwrap()).collect();
    for at in 0..36 {
        let there: String = uuids
            .iter()
            .filter_map(|uuid| uuid.chars().nth(at))
            .collect();
        ours += &format!("uuid\t{at}\t{}\n", seen(&there));
    }
    assert_eq!(ours, golden);
}

/// `wp_generate_uuid4()` from a source that fails, and from one that
/// draws every byte as 0: the version and variant bits stand alone.
#[test]
fn uuids_take_their_bits_from_the_source() {
    let failing = |_: &mut [u8]| Err(io::Error::other("no entropy"));
    assert_eq!(
        uuid4_from(&mut { failing }).unwrap_err().to_string(),
        "no entropy"
    );
    let zeros = |bytes: &mut [u8]| {
        bytes.fill(0);
        Ok(())
    };
    let uuid = uuid4_from(&mut { zeros }).unwrap();
    assert_eq!(uuid, "00000000-0000-4000-8000-000000000000");
}

/// A `constants` list of the named keys and salts, each valued `name value`.
fn keyed(names: &[&'static str]) -> Vec<(&'static str, Vec<u8>)> {
    names
        .iter()
        .map(|name| (*name, format!("{name} value").into_bytes()))
        .collect()
}

/// `missing_salts()` names none when the eight are there, and every one of
/// them in `wp_salt()`'s order when neither the constants nor the options
/// hold one; `SECRET_KEY` stands for the keys and `SECRET_SALT` for the
/// `auth` salt, as in `wp_salt()`; a shared or empty value is no value.
#[test]
fn missing_salts_names_the_keys_and_salts_with_no_source() {
    let all = [
        "AUTH_KEY",
        "SECURE_AUTH_KEY",
        "LOGGED_IN_KEY",
        "NONCE_KEY",
        "AUTH_SALT",
        "SECURE_AUTH_SALT",
        "LOGGED_IN_SALT",
        "NONCE_SALT",
    ];
    let values = keyed(&all);
    let set: Vec<(&str, &[u8])> = values
        .iter()
        .map(|(name, value)| (*name, value.as_slice()))
        .collect();
    let none = |_: &str| None;
    assert!(missing_salts(&set, none).is_empty());
    let empty: [(&str, &[u8]); 0] = [];
    assert_eq!(missing_salts(&empty, none), all);
    // The options answer for the keys and salts they name, empty and "0"
    // for nothing as PHP's truth gives them.
    let option = |name: &str| match name {
        "auth_key" | "auth_salt" => Some(b"stored".to_vec()),
        "secure_auth_key" => Some(b"0".to_vec()),
        _ => None,
    };
    assert_eq!(
        missing_salts(&empty, option),
        [
            "SECURE_AUTH_KEY",
            "LOGGED_IN_KEY",
            "NONCE_KEY",
            "SECURE_AUTH_SALT",
            "LOGGED_IN_SALT",
            "NONCE_SALT"
        ]
    );
    // `SECRET_KEY` stands for every key and `SECRET_SALT` for the auth
    // salt; the other salts have no stand in.
    let secrets = keyed(&["SECRET_KEY", "SECRET_SALT"]);
    let secret: Vec<(&str, &[u8])> = secrets
        .iter()
        .map(|(name, value)| (*name, value.as_slice()))
        .collect();
    assert_eq!(
        missing_salts(&secret, none),
        ["SECURE_AUTH_SALT", "LOGGED_IN_SALT", "NONCE_SALT"]
    );
    // A value two names share is a duplicated key, which `wp_salt()` takes
    // for none, and an empty one is no value either way.
    let shared = [("AUTH_KEY", &b"same"[..]), ("AUTH_SALT", &b"same"[..])];
    assert_eq!(missing_salts(&shared, none), all);
    let blank = [("AUTH_KEY", &b""[..]), ("AUTH_SALT", &b"x"[..])];
    let missing = missing_salts(&blank, none);
    assert!(missing.contains(&"AUTH_KEY"));
    assert!(!missing.contains(&"AUTH_SALT"));
    assert_eq!(missing.len(), 7);
}

/// A byte at or above the largest multiple of 62 below 256 is thrown
/// away, so no character is likelier than another; a failing source ends
/// the draw with its error.
#[test]
fn generated_characters_reject_biased_bytes() {
    let chars = &b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"[..];
    let mut calls = 0;
    let fill = |buf: &mut [u8]| {
        calls += 1;
        // 248 and above fall outside the even range; 247 is its last byte.
        buf.fill(255);
        buf[0] = 247;
        buf[1] = 0;
        Ok(())
    };
    assert_eq!(sessions::generated(fill, 2, chars).unwrap(), "9a");
    assert_eq!(calls, 1);
    let failing = |_: &mut [u8]| Err(io::Error::other("no source"));
    assert!(sessions::generated(failing, 2, chars).is_err());
}

/// The salt bytes that `phpass`'s `encode64()` wrote as `chars`.
fn decoded_salt(chars: &[u8]) -> [u8; 6] {
    let value = |c: &u8| PHPASS_ALPHABET.iter().position(|a| a == c).unwrap() as u32;
    let mut salt = [0; 6];
    for (group, out) in chars.chunks(4).zip(salt.chunks_mut(3)) {
        let n = group
            .iter()
            .enumerate()
            .fold(0, |n, (i, c)| n | value(c) << (6 * i));
        out.copy_from_slice(&n.to_le_bytes()[..3]);
    }
    salt
}

/// A hash PHP's `PasswordHash( 8, true )` made of `pw` (the vector of the
/// comment post golden) is the one built from its own salt, and verifies.
#[test]
fn post_password_hash_is_phpass_portable() {
    let php = b"$P$BFzroBKJgtcSLIksDUxRimUUJiGnld0";
    let made = postpass::hash_post_password_with(b"pw", decoded_salt(&php[4..12]));
    assert_eq!(made, php);
    assert!(postpass::cookie_matches(b"pw", php));
    assert!(!postpass::cookie_matches(b"pw2", php));
    let random = postpass::hash_post_password(b"pw");
    assert_eq!((random.len(), &random[..4]), (34, &b"$P$B"[..]));
    assert!(postpass::cookie_matches(b"pw", &random));
}

/// A random source that fails leaves `*`, which matches nothing.
#[test]
fn post_password_hash_without_randomness_is_a_star() {
    let hash = postpass::hash_drawn(b"pw", Err(io::Error::other("no random")));
    assert_eq!(hash, b"*");
    assert!(!postpass::cookie_matches(b"pw", &hash));
}

/// A password over 4096 bytes hashes to `*`, which matches nothing.
#[test]
fn post_password_hash_of_a_long_password_is_a_star() {
    let long = vec![b'a'; 4097];
    assert_eq!(postpass::hash_post_password_with(&long, [0; 6]), b"*");
    assert_eq!(
        postpass::hash_post_password_with(&long[..4096], [0; 6]).len(),
        34
    );
    let ok = postpass::hash_post_password_with(&long[..4096], [1; 6]);
    assert!(postpass::cookie_matches(&long[..4096], &ok));
    assert!(!postpass::cookie_matches(&long, &ok));
}

/// `post_password_required()`: no password, no need (`0` is none); else the
/// cookie must be a 34 byte `$P$B` hash of it, whatever else was sent.
#[test]
fn post_password_required_follows_php() {
    let hash = postpass::hash_post_password_with(b"pw", [7; 6]);
    assert!(!postpass::post_password_required(b"", None));
    assert!(!postpass::post_password_required(b"0", None));
    assert!(postpass::post_password_required(b"pw", None));
    assert!(!postpass::post_password_required(b"pw", Some(&hash)));
    assert!(postpass::post_password_required(b"other", Some(&hash)));
    assert!(postpass::post_password_required(b"pw", Some(b"pw")));
    assert!(postpass::post_password_required(b"pw", Some(b"*")));
    assert!(postpass::post_password_required(b"pw", Some(b"")));
    // Other costs, other prefixes and other lengths are no match, and take no time.
    let mut costly = hash.clone();
    costly[3] = b'D';
    assert!(postpass::post_password_required(b"pw", Some(&costly)));
    assert!(postpass::post_password_required(b"pw", Some(&hash[..33])));
    assert!(postpass::post_password_required(
        b"pw",
        Some(&[&hash[..], b"x"].concat())
    ));
    let mut other = hash.clone();
    other[0] = b'#';
    assert!(postpass::post_password_required(b"pw", Some(&other)));
}

/// A request's checks hash each password once, answer as
/// `post_password_required` does, and past 32 different passwords open none.
#[test]
fn a_requests_checks_are_memoised_and_capped() {
    let hash = postpass::hash_post_password_with(b"pw", [7; 6]);
    let mut checks = postpass::Checks::default();
    assert!(!checks.required(b"", Some(&hash)));
    assert!(!checks.required(b"0", None));
    assert!(checks.required(b"pw", None));
    assert!(!checks.required(b"pw", Some(&hash)));
    assert!(!checks.required(b"pw", Some(&hash)));
    assert!(checks.required(b"other", Some(&hash)));
    let mut full = postpass::Checks::default();
    for n in 0..postpass::MAX_CHECKS {
        assert!(full.required(format!("x{n}").as_bytes(), Some(&hash)));
    }
    assert!(
        full.required(b"pw", Some(&hash)),
        "the 33rd password is not checked"
    );
    assert!(
        full.required(b"x0", Some(&hash)),
        "a remembered one answers as before"
    );
    let mut last = postpass::Checks::default();
    for n in 0..postpass::MAX_CHECKS - 1 {
        last.required(format!("x{n}").as_bytes(), Some(&hash));
    }
    assert!(
        !last.required(b"pw", Some(&hash)),
        "the 32nd password is checked"
    );
}
