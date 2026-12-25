// SPDX-License-Identifier: AGPL-3.0-or-later

//! The features of a type as `post-type-support.tsv` records PHP's.

use hyscribe_phpser::json_decode;

use super::*;

/// The features `args` leave, sorted, as the golden writes them.
fn shown(args: &Value) -> String {
    let mut shown: Vec<String> = features(args.as_array().unwrap_or_default())
        .into_iter()
        .map(|(name, given)| {
            let given = if given == Value::Bool(true) {
                "1"
            } else {
                "args"
            };
            format!("{}={given}", String::from_utf8_lossy(&name))
        })
        .collect();
    shown.sort();
    shown.join(",")
}

/// Every case of the golden: the features a call sequence leaves are PHP's,
/// and a call the argument cannot hold is refused, never otherwise.
#[test]
fn features_are_php_s() {
    let golden = include_str!("../../tests/golden/post-type-support.tsv");
    let mut seen = 0;
    for line in golden.lines() {
        let [name, supports, calls, php] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let args = match supports {
            "-" => r#"{"public":true}"#.to_string(),
            supports => format!(r#"{{"public":true,"supports":{supports}}}"#),
        };
        let mut args = json_decode(args.as_bytes()).unwrap();
        let mut refused = false;
        for call in calls.split(',').filter(|call| !call.is_empty()) {
            let (change, feature) = call.split_at(1);
            let change = if change == "+" {
                Change::Add
            } else {
                Change::Remove
            };
            match changed(&args, feature, change) {
                Ok(next) => args = next,
                Err(SdkError::Invalid(_)) => refused = true,
                Err(other) => panic!("{name}: {other:?}"),
            }
        }
        assert_eq!(refused, name.starts_with("refused-"), "{name}");
        if !refused {
            assert_eq!(shown(&args), php, "{name}");
        }
        seen += 1;
    }
    assert_eq!(seen, 21);
}

/// The argument written back reads as the features it was changed to, and
/// keeps its other entries.
#[test]
fn the_arguments_are_written_back() {
    let args = json_decode(br#"{"public":true,"supports":["title","editor"]}"#).unwrap();
    let removed = changed(&args, "title", Change::Remove).unwrap();
    assert_eq!(
        removed,
        json_decode(br#"{"public":true,"supports":["editor","autosave"]}"#).unwrap()
    );
    // No features left is `false`, which gives none, where `[]` gives the default.
    let none = json_decode(br#"{"supports":["title"]}"#).unwrap();
    let none = changed(&none, "title", Change::Remove).unwrap();
    assert_eq!(none, json_decode(br#"{"supports":false}"#).unwrap());
    // A feature with arguments keeps them under its name.
    let given = json_decode(br#"{"supports":{"editor":{"notes":true}}}"#).unwrap();
    let added = changed(&given, "excerpt", Change::Add).unwrap();
    assert_eq!(shown(&added), "autosave=1,editor=args,excerpt=1");
    // Arguments that are no object get a `supports` of their own.
    let bare = changed(&Value::Null, "excerpt", Change::Add).unwrap();
    assert_eq!(shown(&bare), "autosave=1,editor=1,excerpt=1,title=1");
}
