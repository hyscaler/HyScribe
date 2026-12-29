// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{Key, Value, parse_str};

use super::*;
use crate::tests::Role;

fn fields(query: &str) -> Vec<(Key, Value)> {
    match parse_str(query.as_bytes()) {
        Value::Array(fields) => fields,
        _ => Vec::new(),
    }
}

/// `id/base/action/post_type/taxonomy/is_block_editor` of a request.
fn screen(variant: &'static str, hook: &str, get: &str, post: &str) -> String {
    let (get, post) = (fields(get), fields(post));
    let asked = Asked {
        get: &get,
        post: &post,
        referer: None,
        uri: b"",
        home: "",
        user: 1,
        now: 0,
        ip: b"",
        agent: b"",
        form: None,
    };
    let screen = current_screen(&Role(variant), hook, &asked);
    format!(
        "{}/{}/{}/{}/{}/{}",
        screen.id,
        screen.base,
        screen.action,
        screen.post_type,
        screen.taxonomy,
        u8::from(screen.is_block_editor)
    )
}

/// The screens `reference/shop-admin/golden.sh` does not ask for: types and
/// taxonomies that do not exist, a posted post and an extension's own types.
#[test]
fn a_request_has_its_screen() {
    let default = "default:administrator";
    let mixed = "mixed:administrator";
    let own = "e5own:administrator";
    let subscriber = "default:subscriber";
    for (variant, hook, get, post, expected) in [
        (default, "index.php", "", "", "dashboard/dashboard////0"),
        (default, "link-add.php", "", "", "link/link/add///0"),
        (default, "media-new.php", "", "", "media/media/add///0"),
        (default, "edit.php", "post_type=none", "", "edit-/edit////0"),
        (
            default,
            "edit.php",
            "post_type[]=page",
            "",
            "edit-/edit////0",
        ),
        (
            default,
            "users.php",
            "post_type=page",
            "",
            "users/users//page//0",
        ),
        (
            default,
            "term.php",
            "taxonomy=none",
            "",
            "edit-/term//post//0",
        ),
        (
            default,
            "upload.php",
            "post_type=page",
            "",
            "upload/upload//attachment//0",
        ),
        (own, "edit.php", "post_type=none", "", "edit-/edit////0"),
        (own, "term.php", "taxonomy=none", "", "edit-/term//post//0"),
        (default, "post.php", "post=1", "", "post/post//post//1"),
        (default, "post.php", "", "post_ID=2", "page/post//page//1"),
        (
            default,
            "post.php",
            "post=1",
            "post_ID=2",
            "post/post//post//1",
        ),
        (default, "post.php", "post=999999", "", "post/post//post//0"),
        // Post 2 is a page, whose type is not told to who may not edit it.
        (subscriber, "post.php", "post=2", "", "post/post//post//0"),
        (default, "post.php", "post=2", "", "page/post//page//1"),
        (default, "post.php", "post=-1", "", "post/post//post//0"),
        (
            default,
            "post-new.php",
            "post_type=attachment",
            "",
            "attachment/post/add/attachment//0",
        ),
        (
            mixed,
            "post-new.php",
            "post_type=ext_sheet",
            "",
            "ext_sheet/post/add/ext_sheet//1",
        ),
        (
            mixed,
            "post-new.php",
            "post_type=ext_item",
            "",
            "ext_item/post/add/ext_item//0",
        ),
        (
            own,
            "edit.php",
            "post_type=ext_ticket",
            "",
            "edit-ext_ticket/edit//ext_ticket//0",
        ),
        (
            own,
            "edit-tags.php",
            "taxonomy=ext_label&post_type=ext_ticket",
            "",
            "edit-ext_label/edit-tags//ext_ticket/ext_label/0",
        ),
        (
            own,
            "toplevel_page_shop",
            "page=shop",
            "",
            "toplevel_page_shop/toplevel_page_shop////0",
        ),
    ] {
        assert_eq!(
            screen(variant, hook, get, post),
            expected,
            "{hook} {get} {post}"
        );
    }
}
