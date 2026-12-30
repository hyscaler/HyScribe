// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::{hs_admin_page, unhex};

use super::*;
use crate::admin_bar::Browser;
use crate::media::attachment::{AttachmentArgs, attachment_edit};
use crate::tests::{BROWSER, Role, SITE, first_difference, request};

/// The answer of `screen` in `variant` to `role`, as the golden keeps it.
pub(super) fn answer(variant: &str, role: &str, screen: &str) -> Option<String> {
    let site = Role(Box::leak(format!("{variant}:{role}").into_boxed_str()));
    let (file, query) = screen.split_once('?').unwrap_or((screen, ""));
    let answer = if file == "post-new.php" {
        post_new(&site, &NewPostArgs::parse(query)?)?
    } else {
        let uri = format!("/hs-admin/post?{query}");
        let canonical = format!("{SITE}{uri}");
        let browser: &Browser = &BROWSER;
        let args = AttachmentArgs::parse(query, None)?;
        attachment_edit(&site, &args, &request(&canonical, &uri, browser))?
    };
    let die = |status: u16, message: &str| {
        let page = crate::die::page(true, "HyScribe &rsaquo; Error", message);
        format!("{status}\t{}", String::from_utf8(page).unwrap())
    };
    Some(match answer {
        Answer::Page(page) => page,
        Answer::Redirect(to) | Answer::DiedRedirecting(to, _) => format!("302\t{to}"),
        Answer::Denied(message) => die(403, message),
        Answer::Missing(message) => die(404, message),
        Answer::Conflict(message) => die(409, message),
        Answer::Died(message) => die(500, message),
        Answer::Again(_) | Answer::PrivacySaved(_) => unreachable!("the editor is no user form"),
        Answer::Forbidden(_) => unreachable!("only the Customizer refuses so"),
    })
}

/// Every refusal of `reference/post-edit/golden.sh`.
#[test]
fn refusals_are_php_s() {
    let golden = include_str!("../../tests/golden/post-edit.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let php = String::from_utf8(unhex(f[3])).unwrap();
        // A redirect leads to hs-admin's screen.
        let php = if php.starts_with("302") {
            hs_admin_page(&php)
        } else {
            php
        };
        let ours = answer(f[0], f[2], f[1]).unwrap_or_default();
        if ours != php {
            let difference = first_difference(&php, &ours);
            failures.push(format!("{} {} {}: {difference}", f[0], f[2], f[1]));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 26);
}

/// The editor's page, the other registered types and arguments not ported
/// are not answered.
#[test]
fn the_editor_is_not_ported() {
    for (variant, role, screen) in [
        ("default", "administrator", "post-new.php"),
        ("default", "editor", "post-new.php?post_type=page"),
        (
            "default",
            "administrator",
            "post-new.php?post_type=wp_block",
        ),
        ("default", "subscriber", "post-new.php?post_type=revision"),
        (
            "default",
            "administrator",
            "post-new.php?post_type=page&taxonomy=x",
        ),
        ("default", "administrator", "post-new.php?post_type[]=page"),
        ("default", "author", "post.php?post=1&action=edit"),
        ("default", "editor", "post.php?post=2&action=edit"),
        ("a8lock", "administrator", "post.php?post=827&action=edit"),
    ] {
        assert_eq!(answer(variant, role, screen), None, "{role} {screen}");
    }
}

/// A missing theme's classic menu turns the same users away.
#[test]
fn a_missing_theme_refuses_alike() {
    for (role, screen) in [
        ("subscriber", "post-new.php"),
        ("contributor", "post-new.php?post_type=page"),
    ] {
        let refused = answer("default", role, screen);
        assert!(refused.as_deref().unwrap().starts_with("403\t"));
        assert_eq!(answer("g9gone", role, screen), refused, "{role} {screen}");
    }
}

/// The Classic Editor plugin's arguments change no refusal; others are not
/// ported.
#[test]
fn the_classic_editor_s_arguments_change_no_refusal() {
    let site = Role("subscriber");
    let refused = |query: &str| {
        let args = NewPostArgs::parse(query);
        args.map(|args| post_new(&site, &args).is_some())
    };
    let read = "classic-editor=1&classic-editor__forget&other=1&message=1&revision=2";
    assert_eq!((refused(""), refused(read)), (Some(true), Some(true)));
    for unported in super::UNPORTED {
        assert_eq!(refused(&format!("{unported}=1")), None, "{unported}");
    }
}

/// The notice a new post's address names is kept for the classic editor.
#[test]
fn a_new_post_keeps_the_notice_of_its_address() {
    let args = NewPostArgs::parse("message=5&revision=3&other=1").unwrap();
    assert_eq!(args.message.as_deref(), Some("5"));
    assert_eq!(args.revision.as_deref(), Some("3"));
    let none = NewPostArgs::parse("other=1").unwrap();
    assert_eq!((none.message, none.revision), (None, None));
}

/// The fields a new post starts with: escaped, and none of a lone 0.
#[test]
fn a_new_post_takes_the_fields_of_its_address() {
    let filled = |query: &str| {
        let args = NewPostArgs::parse(query).unwrap();
        let mut post = Post {
            title: b"Auto Draft".to_vec(),
            ..Post::default()
        };
        args.fill(&mut post);
        let fields = [post.title, post.content, post.excerpt];
        fields.map(|field| String::from_utf8(field).unwrap())
    };
    assert_eq!(
        filled("post_title=a+%3Cb%3E&content=%22c%22&excerpt=d%27s"),
        ["a &lt;b&gt;", "&quot;c&quot;", "d&#039;s"]
    );
    assert_eq!(filled("post_title=0&content=00&excerpt="), ["", "00", ""]);
}
