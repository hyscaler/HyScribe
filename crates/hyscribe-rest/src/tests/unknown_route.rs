// SPDX-License-Identifier: AGPL-3.0-or-later

//! The endpoints of a post type's routes, called for a route of no type,
//! which each refuses as not ported rather than serving it as the posts'.

use hyscribe_phpser::{Key, Value};

use super::{Oracle, content};
use crate::posts::{Kind, type_endpoints};
use crate::request::Params;
use crate::{Context, RestError};

fn unknown() -> Params {
    let id = |name: &str| (Key::String(name.as_bytes().to_vec()), Value::Int(1));
    Params {
        method: "GET".into(),
        route: "/wp/v2/ext-tickets",
        json: Vec::new(),
        post: Vec::new(),
        get: Vec::new(),
        url: vec![id("id"), id("parent")],
        defaults: Vec::new(),
    }
}

#[test]
fn a_route_of_no_type_is_not_served_by_any_endpoint() {
    let oracle = Oracle::over(content::default_install(), false);
    let context = Context {
        catalog: Default::default(),
        site: &oracle,
        user: 1,
        head: false,
        uri: b"/",
        parameters: false,
        remote_addr: b"",
        postpass: None,
        postpass_checks: Default::default(),
        user_agent: None,
        host: b"",
        now: 0,
        given: (None, None),
    };
    let params = unknown();
    let mut checked = 0;
    let refused = RestError::not_ported().data;
    let mut endpoints = Vec::new();
    for single in [false, true] {
        endpoints.extend(type_endpoints(Kind::Post, single));
    }
    // The revisions' callbacks run after their permission checks found the
    // parent, which is the permission's alone to refuse.
    let history = "/wp/v2/posts/(?P<id>[\\d]+)/autosaves";
    for endpoint in crate::revisions::endpoints(history).unwrap() {
        let refused = (endpoint.permission)(&context, &params).unwrap_err();
        assert_eq!(refused.data, RestError::not_ported().data);
        checked += 1;
    }
    for (at, endpoint) in endpoints.into_iter().enumerate() {
        let permission = (endpoint.permission)(&context, &params);
        assert_eq!(permission.unwrap_err().data, refused, "{at}");
        checked += 1;
        if let Some(callback) = endpoint.callback {
            let answer = callback(&context, &params);
            assert_eq!(answer.unwrap_err().data, refused, "{at}");
            checked += 1;
        }
    }
    assert!(checked >= 8, "{checked}");
    // A save of such a route is planned for none, and its arguments' own
    // status is not exempted from validation by a post that is not found.
    let planned = crate::posts::write::planned_save(&context, &params, |save| {
        crate::posts::write::Write::Save(Box::new(save))
    });
    assert_eq!(planned.unwrap_err().data, refused);
    let args = crate::posts::args::save(Kind::Post);
    let checked = args.iter().filter(|arg| arg.validate).count();
    assert!(checked > 0);
    let kept = crate::posts::write::status_args(&context, &params, args);
    assert_eq!(kept.iter().filter(|arg| arg.validate).count(), checked);
}
