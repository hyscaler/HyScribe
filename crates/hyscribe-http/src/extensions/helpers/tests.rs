// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

/// Each function is HyScribe's own port, answering as PHP does
/// (`reference/sdk/helpers-golden.php`); `wp_kses()` keeps what its list
/// allows, and text these do not take is refused.
#[tokio::test(flavor = "multi_thread")]
async fn helpers_run_the_host_s_ports() {
    let site = crate::tests::oracle_site().await;
    let golden = include_str!("../../../../hyscribe-sdk/tests/golden/helpers.tsv");
    let mut seen = 0;
    for line in golden.lines() {
        let [function, input, output] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        if !NAMES.contains(&function) {
            continue;
        }
        let input = Value::String(hyscribe_testkit::unhex(input));
        let answer = answer(&site, function, &[input]);
        assert_eq!(
            answer,
            Ok(Value::String(hyscribe_testkit::unhex(output))),
            "{line}"
        );
        seen += 1;
    }
    assert_eq!(seen, 14);
    let allowed = text("{\"a\":{\"href\":true}}");
    let kept = answer(
        &site,
        "wp_kses",
        &[text("<a href=\"/x\" id=\"y\">a</a><b>b</b>"), allowed],
    );
    assert_eq!(kept, Ok(text("<a href=\"/x\">a</a>b")));
    assert_eq!(answer(&site, "wp_kses", &[text("a")]), Err(UNSERVED));
    assert_eq!(answer(&site, "esc_js", &[Value::Int(1)]), Err(UNSERVED));
}
