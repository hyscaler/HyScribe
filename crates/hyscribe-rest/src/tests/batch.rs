// SPDX-License-Identifier: AGPL-3.0-or-later

//! Batch requests: `batch.tsv`'s checks and answers that write nothing,
//! the batches that write answered 501 by a site without a writer, and
//! what answers a batch 501 before anything is written.

use hyscribe_phpser::{Key, Value};

use super::*;

#[test]
fn batches_are_checked_as_php_checks_them() {
    let golden = include_str!("../../tests/golden/batch.tsv");
    let refused = |case: &RestCase| case.flag("refused");
    let goldens = [(content::default_install(), golden, false)];
    let (failures, not_served) = mismatches(&goldens, true, &refused);
    assert!(
        failures.is_empty(),
        "{} failures\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!((rest_cases(golden).len(), not_served), (6 * 28, 40));
}

/// `who`'s batch of `requests`, JSON, over `content`.
fn batch(content: &'static Content, who: &str, requests: &str) -> Served {
    let case = RestCase {
        who: who.into(),
        method: "POST".into(),
        target: "/?rest_route=/batch/v1".into(),
        flags: "json".into(),
        status: 0,
        headers: Vec::new(),
        body: Vec::new(),
        sent: format!(r#"{{"requests":[{requests}]}}"#).into_bytes(),
    };
    serve_over(content, &case)
}

/// A request without a path, to a route not ported, or to the widgets PHP
/// would store answers the batch 501; so does a write not ported that its
/// permission check lets through, before anything is written.
#[test]
fn requests_not_ported_answer_the_batch_501() {
    let default = content::default_install();
    for request in [r#"{"path":"?x=1"}"#, r#"{"path":"/wp/v2/plugins"}"#] {
        assert_eq!(batch(default, "visitor", request).status, 501, "{request}");
    }
    // The widgets' sub-request is refused as PHP refuses it, for a visitor,
    // whatever the stored form of the widgets: the 501 is for one who may
    // manage them.
    let delete_widget = r#"{"method":"DELETE","path":"/wp/v2/widgets/block-2"}"#;
    let refused = batch(default, "visitor", delete_widget);
    assert_eq!(refused.status, 207);
    let body = String::from_utf8_lossy(&refused.body).into_owned();
    assert!(body.contains("rest_cannot_manage_widgets") && body.contains("401"));
    assert_eq!(batch(default, "administrator", delete_widget).status, 501);
    // A term's meta is not ported, so a request giving it is not answered.
    let meta = r#"{"path":"/wp/v2/categories","body":{"name":"x","meta":{}}}"#;
    assert_eq!(batch(default, "administrator", meta).status, 501);
    let unported = r#"{"path":"/wp/v2/posts","body":{"title":"x"}},{"path":"/wp/v2/plugins"}"#;
    // Answered before the post is planned, let alone written.
    let body = format!(r#"{{"requests":[{unported}]}}"#);
    let request = Request {
        method: "POST",
        route: b"/batch/v1",
        uri: b"/",
        get: &[],
        post: &[],
        cookie_user: 1,
        origin: None,
        nonce: Some(b"%nonce%"),
        own_nonce: None,
        method_override: None,
        content_type: Some(b"application/json"),
        body: body.as_bytes(),
        remote_addr: b"",
        postpass: None,
        user_agent: None,
        host: None,
        now: 0,
        client: None,
    };
    let oracle = Oracle::over(default, false);
    let answered = answer(&oracle, &request)
        .served()
        .map(|served| served.status);
    assert_eq!(answered, Some(501));
    let refusals = r#"{"path":"/wp/v2/posts","body":{"title":"x"}},{"method":"DELETE","path":"/wp/v2/widgets/block-2"}"#;
    let refused = batch(default, "visitor", refusals);
    assert_eq!(refused.status, 207);
    let body = String::from_utf8_lossy(&refused.body).into_owned();
    assert!(body.contains("rest_cannot_create") && body.contains("rest_cannot_manage_widgets"));
}

/// A request whose permission check passes and whose write is not ported
/// answers the batch 501, the write before it left unmade.
#[test]
fn a_write_not_ported_stops_the_batch_before_the_first_one() {
    let site = super::widgets::listing();
    let ask = |requests: &str| {
        let case = RestCase {
            who: "administrator".into(),
            method: "POST".into(),
            target: "/?rest_route=/batch/v1".into(),
            flags: "json".into(),
            status: 0,
            headers: Vec::new(),
            body: Vec::new(),
            sent: format!(r#"{{"requests":[{requests}]}}"#).into_bytes(),
        };
        serve_with(&site, &case).status
    };
    let put = |form: &str| {
        format!(
            r#"{{"method":"PUT","path":"/wp/v2/widgets/block-2","body":{{"form_data":"{form}"}}}}"#
        )
    };
    assert_eq!(ask(&put("delete_widget=")), 207);
    let after = [put("delete_widget="), put("delete_widget=1")].join(",");
    assert_eq!(ask(&after), 501);
}

/// The batch of the checked parameter `requests`, as `serve` answers it:
/// a status and data, `None` when it halts.
fn served_requests(requests: Option<Value>) -> Option<(u16, Value)> {
    let oracle = Oracle::over(content::default_install(), false);
    let context = crate::Context {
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
        endpoint_nonce: None,
    };
    let mut params = crate::request::Params::default();
    if let Some(requests) = requests {
        params.set("requests", requests);
    }
    let answered = crate::batch::serve(&context, &mut params).ok();
    answered.map(|response| (response.status, response.data))
}

/// An endpoint with no callback and no write ported answers a request whose
/// checks pass as not ported, which is sent 501, and one whose checks fail
/// with their error.
#[test]
fn a_write_not_ported_is_not_ported_once_its_checks_pass() {
    let oracle = Oracle::over(content::default_install(), false);
    let context = crate::Context {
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
        endpoint_nonce: None,
    };
    let endpoint = crate::Endpoint {
        args: Vec::new(),
        permission: |_, _| Ok(()),
        callback: None,
    };
    let code = |checked: Result<(), crate::response::RestError>| {
        let params = crate::request::Params::default();
        let Ok((answered, _)) = crate::responded(&context, &endpoint, (params, None, checked))
        else {
            panic!("halted");
        };
        answered.err().map(|error| error.code)
    };
    assert_eq!(code(Ok(())), Some(crate::response::NOT_PORTED));
    let refused = crate::response::RestError::status("rest_forbidden", "No.", 403);
    assert_eq!(code(Err(refused)), Some("rest_forbidden"));
}

/// Parameters the route's arguments would have refused, requests that are no
/// array or hold what is no request, are read as none and as a request that
/// gives nothing.
#[test]
fn requests_that_are_no_array_are_read_as_none() {
    let none = Some((
        207,
        crate::response::object([("responses", crate::response::list(Vec::new()))]),
    ));
    assert_eq!(served_requests(None), none);
    for requests in [Value::Int(1), Value::String(b"x".to_vec())] {
        assert_eq!(served_requests(Some(requests)), none);
    }
    let held = |request: Value| Value::Array(vec![(Key::Int(0), request)]);
    let nothing = served_requests(Some(held(Value::Array(Vec::new()))));
    assert_ne!(nothing, none);
    for request in [Value::Null, Value::Int(1), Value::String(b"x".to_vec())] {
        assert_eq!(served_requests(Some(held(request))), nothing);
    }
}

/// A batch's writes are planned one at a time, each resumed with what the
/// write before it came to, and the batch answered once the last is written.
#[test]
fn a_batch_resumes_write_after_write() {
    let body = r#"{"requests":[{"path":"/wp/v2/posts","body":{"title":"a"}},{"path":"/wp/v2/posts","body":{"title":"b"}}]}"#;
    let request = Request {
        method: "POST",
        route: b"/batch/v1",
        uri: b"/",
        get: &[],
        post: &[],
        cookie_user: 1,
        origin: None,
        nonce: Some(b"%nonce%"),
        own_nonce: None,
        method_override: None,
        content_type: Some(b"application/json"),
        body: body.as_bytes(),
        remote_addr: b"",
        postpass: None,
        user_agent: None,
        host: None,
        now: 0,
        client: None,
    };
    let oracle = Oracle::over(content::default_install(), false);
    let mut answered = answer(&oracle, &request);
    let mut writes = 0;
    let served = loop {
        match answered {
            Answer::Served(served) | Answer::Fatal(served) => break served,
            Answer::Write(pending) => {
                writes += 1;
                let refused = Outcome::Refused("empty_content");
                answered = written(&oracle, &request, *pending, refused);
            }
        }
    };
    assert_eq!((writes, served.status), (2, 207));
    let body = String::from_utf8_lossy(&served.body).into_owned();
    assert_eq!(body.matches("empty_content").count(), 2, "{body}");
}

/// A request planned before the batch's first write that the site, as that
/// write left it, no longer ports answers the batch 501 once it comes to
/// its turn: here the meta a menu item is given, registered by then.
#[test]
fn a_request_the_written_site_does_not_port_stops_the_batch() {
    let body = r#"{"requests":[{"path":"/wp/v2/menu-items","body":{"title":"a","url":"/a"}},{"path":"/wp/v2/menu-items","body":{"title":"b","url":"/b","meta":{"ext_note":"x"}}}]}"#;
    let request = Request {
        method: "POST",
        route: b"/batch/v1",
        uri: b"/",
        get: &[],
        post: &[],
        cookie_user: 1,
        origin: None,
        nonce: Some(b"%nonce%"),
        own_nonce: None,
        method_override: None,
        content_type: Some(b"application/json"),
        body: body.as_bytes(),
        remote_addr: b"",
        postpass: None,
        user_agent: None,
        host: None,
        now: 0,
        client: None,
    };
    let before = Oracle::over(content::default_install(), false);
    let after = Oracle {
        metas: vec![crate::RegisteredMeta {
            subtype: "nav_menu_item".into(),
            key: "ext_note".into(),
            args: hyscribe_phpser::json_decode(
                br#"{"type":"string","single":true,"show_in_rest":true}"#,
            )
            .unwrap(),
        }],
        ..Oracle::over(content::default_install(), false)
    };
    let Answer::Write(pending) = answer(&before, &request) else {
        panic!("not suspended on the first write");
    };
    let refused = Outcome::InvalidText("wpdb's".into());
    let answered = written(&after, &request, *pending, refused);
    let Answer::Served(served) = answered else {
        panic!("not served");
    };
    assert_eq!(served.status, 501);
}

/// Each request of a batch is told a filter as itself, not as the batch.
#[test]
fn a_filter_is_told_the_request_of_a_batch() {
    let body = r#"{"requests":[{"path":"/wp/v2/posts/1","body":{"title":"a"}},{"method":"PUT","path":"/wp/v2/posts/1","body":{"title":"b"}}]}"#;
    let request = Request {
        method: "POST",
        route: b"/batch/v1",
        uri: b"/",
        get: &[],
        post: &[],
        cookie_user: 1,
        origin: None,
        nonce: Some(b"%nonce%"),
        own_nonce: None,
        method_override: None,
        content_type: Some(b"application/json"),
        body: body.as_bytes(),
        remote_addr: b"",
        postpass: None,
        user_agent: None,
        host: None,
        now: 0,
        client: None,
    };
    let oracle = Oracle::over(content::default_install(), false);
    let keeps = std::sync::Arc::new(Keeps::on("rest_prepare_post"));
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = keeps.clone();
    hyscribe_model::hooks::scoped(&dispatch, || {
        let mut answered = answer(&oracle, &request);
        while let Answer::Write(pending) = answered {
            answered = written(&oracle, &request, *pending, Outcome::Written(1));
        }
    });
    let requests = keeps.requests.lock().unwrap();
    let told = requests.iter().map(|request| {
        let Value::Object { properties, .. } = request else {
            panic!("{request:?}");
        };
        let part = |name: &str| hyscribe_phpser::lookup(properties, name).unwrap().clone();
        (part("method"), part("route"))
    });
    let route = || text("/wp/v2/posts/1");
    assert_eq!(
        told.collect::<Vec<_>>(),
        [(text("POST"), route()), (text("PUT"), route())]
    );
}

/// A JSON body of more values than a 2 MiB one can hold is not read, on
/// core's routes and on a batch; one of as many is.
#[test]
fn json_of_too_many_values_is_not_read() {
    let sent = |target: &str, zeros: usize| {
        let case = RestCase {
            who: "visitor".into(),
            method: "POST".into(),
            target: format!("/?rest_route={target}"),
            flags: "json".into(),
            status: 0,
            headers: Vec::new(),
            body: Vec::new(),
            sent: format!(r#"{{"x":[{}0]}}"#, "0,".repeat(zeros - 1)).into_bytes(),
        };
        serve_over(content::default_install(), &case).status
    };
    // The object and the list are values too.
    let most = (1 << 20) - 2;
    assert_eq!(sent("/wp/v2/posts/1", most), 401);
    assert_eq!(sent("/wp/v2/posts/1", most + 1), 501);
    assert_eq!(sent("/batch/v1", most), 400);
    assert_eq!(sent("/batch/v1", most + 1), 501);
}

/// A parameter taken is the one read, and is left in no source.
#[test]
fn a_taken_parameter_is_left_in_no_source() {
    let named = |name: &str, value: Value| (Key::String(name.into()), value);
    let both = |value: Value| vec![named("requests", value), named("_fields", text("f"))];
    let mut params = Params {
        json: both(Value::Null),
        post: both(text("post")),
        get: both(text("get")),
        url: both(text("url")),
        defaults: both(text("defaults")),
        ..Params::default()
    };
    assert_eq!(params.take("requests"), Some(text("post")));
    assert_eq!(params.take("requests"), None);
    for source in [
        &params.json,
        &params.post,
        &params.get,
        &params.url,
        &params.defaults,
    ] {
        assert_eq!(source[..], [named("_fields", text("f"))]);
    }
}
