// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_REST_Response` and `WP_Error` as the server sends them: errors as
//! `rest_convert_error_to_response()` shapes them, links compacted with
//! their curies, and the pagination headers collections send.

use hyscribe_phpser::{Key, Value, add_query_arg, add_query_values, urlencode_deep};

use crate::Halt;
use crate::filters::entry;

/// A `WP_Error` with one code, its message and data.
#[derive(Clone, Debug, PartialEq)]
pub struct RestError {
    /// `WP_Error::get_error_code()`, such as `rest_forbidden`.
    pub code: &'static str,
    /// `WP_Error::get_error_message()`, the text the client sees.
    pub message: String,
    /// The data, `Null` for none.
    pub data: Value,
}

/// The code of [`RestError::not_ported`].
pub(crate) const NOT_PORTED: &str = "hyscribe_not_ported";

/// A PHP array of string keys.
pub(crate) fn object<const N: usize>(entries: [(&str, Value); N]) -> Value {
    Value::Array(
        entries
            .into_iter()
            .map(|(key, value)| (Key::String(key.as_bytes().to_vec()), value))
            .collect(),
    )
}

/// A PHP integer of an ID or count.
pub(crate) fn int(n: u64) -> Value {
    Value::Int(i64::try_from(n).unwrap_or(i64::MAX))
}

/// A PHP string.
pub(crate) fn text(text: impl Into<Vec<u8>>) -> Value {
    Value::String(text.into())
}

impl RestError {
    /// An error with `array( 'status' => $status )` as its data.
    pub fn status(code: &'static str, message: &str, status: u16) -> RestError {
        RestError {
            code,
            message: message.into(),
            data: object([("status", Value::Int(i64::from(status)))]),
        }
    }

    /// What a route answers where it is not ported, which is sent as `501`.
    pub(crate) fn not_ported() -> RestError {
        RestError {
            code: NOT_PORTED,
            message: String::new(),
            data: Value::Null,
        }
    }

    /// A callback failure that ends dispatch before the response filters.
    pub(crate) const FATAL: RestError = RestError {
        code: "hyscribe_fatal",
        message: String::new(),
        data: Value::Null,
    };

    /// Only ordinary REST errors can be embedded or put in an envelope.
    pub(crate) fn dispatched(self) -> Result<Response, Halt> {
        match self.code {
            NOT_PORTED => Err(Halt::NotPorted),
            code if code == Self::FATAL.code => Err(Halt::Fatal),
            _ => Ok(self.into_response()),
        }
    }

    /// `rest_convert_error_to_response()`: the code, message and data, sent
    /// with the data's status, else 500.
    pub(crate) fn into_response(self) -> Response {
        let status = self
            .data
            .get_str("status")
            .filter(|status| status.is_numeric())
            .map_or(500, |status| u16::try_from(status.to_int()).unwrap_or(500));
        let data = object([
            ("code", text(self.code)),
            ("message", text(self.message)),
            ("data", self.data),
        ]);
        Response::new(data, status)
    }
}

/// A response: its status, headers, data and links.
#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    /// The HTTP status, `WP_REST_Response::get_status()`.
    pub status: u16,
    /// The headers, each name once.
    pub headers: Vec<(String, String)>,
    /// `WP_REST_Response::get_data()`, the body before it is JSON encoded.
    pub data: Value,
    /// The links and their relations.
    links: Vec<(String, Value)>,
    /// Whether the totals were set as strings, as the comments' are.
    string_totals: bool,
    /// What a list shows in the response's place: an error is an object of
    /// its own there.
    in_list: Option<Box<Value>>,
}

impl Response {
    /// `new WP_REST_Response( $data, $status )`.
    pub fn new(data: Value, status: u16) -> Response {
        Response {
            status,
            headers: Vec::new(),
            data,
            links: Vec::new(),
            string_totals: false,
            in_list: None,
        }
    }

    /// The totals' headers as strings, which a data array holds as such
    /// (`(string) $total_comments`).
    pub(crate) fn totals_as_strings(&mut self) {
        self.string_totals = true;
    }

    /// Whether [`Response::totals_as_strings`] was called.
    pub(crate) fn totals_are_strings(&self) -> bool {
        self.string_totals
    }

    /// `header( $key, $value )`.
    pub fn header(&mut self, key: &str, value: &str) {
        self.headers.retain(|(name, _)| name != key);
        self.headers.push((key.into(), value.into()));
    }

    /// `add_link( $rel, $href )`.
    pub fn add_link(&mut self, rel: &str, href: String) {
        self.add_link_with(rel, href, Vec::new());
    }

    /// `add_link( $rel, $href, $attributes )`.
    pub(crate) fn add_link_with(
        &mut self,
        rel: &str,
        href: String,
        attributes: Vec<(&str, Value)>,
    ) {
        let mut link: Vec<(Key, Value)> = attributes
            .into_iter()
            .map(|(name, value)| (Key::String(name.as_bytes().to_vec()), value))
            .collect();
        link.push((Key::String(b"href".to_vec()), text(href)));
        self.add_link_attributes(rel, Value::Array(link));
    }

    /// A link to `rel` as `get_response_links()` gives it.
    pub(crate) fn add_link_attributes(&mut self, rel: &str, link: Value) {
        self.links.push((rel.into(), link));
    }

    /// The response shown as `value` in a list.
    pub(crate) fn listed_as(self, value: Value) -> Response {
        Response {
            in_list: Some(Box::new(value)),
            ..self
        }
    }

    /// Whether an error stands in the item's place.
    pub(crate) fn replaced(&self) -> bool {
        self.in_list.is_some()
    }

    /// The `WP_REST_Response` a callback is handed, `data` in place of its
    /// own, its links under their relations.
    pub(crate) fn as_object(&self, data: Value) -> Value {
        let headers = self.headers.iter();
        let headers = headers.map(|(name, value)| entry(name, text(value.as_str())));
        let mut links: Vec<(Key, Vec<Value>)> = Vec::new();
        for (rel, link) in &self.links {
            let attributes = link.as_array().unwrap_or_default().iter();
            // The hints are added as the response is sent.
            let sent = [b"href".as_slice(), b"targetHints"];
            let own = attributes
                .filter(|(key, _)| !sent.iter().any(|name| *key == Key::String(name.to_vec())));
            let link = object([
                ("href", link.get_str("href").cloned().unwrap_or_default()),
                ("attributes", Value::Array(own.cloned().collect())),
            ]);
            let rel = Key::String(rel.as_bytes().to_vec());
            match links.iter_mut().find(|(known, _)| *known == rel) {
                Some((_, links)) => links.push(link),
                None => links.push((rel, vec![link])),
            }
        }
        let links = links.into_iter().map(|(rel, links)| (rel, list(links)));
        Value::Object {
            class: b"WP_REST_Response".to_vec(),
            properties: vec![
                entry("data", data),
                entry("headers", Value::Array(headers.collect())),
                entry("status", Value::Int(self.status.into())),
                entry("links", Value::Array(links.collect())),
            ],
        }
    }

    /// What a callback answered in the response's place, its data through
    /// `restore`: a response's data, status and links, an error, or data
    /// alone. Headers are the host's.
    pub(crate) fn answered(self, answer: Value, restore: impl FnOnce(Value) -> Value) -> Response {
        // An object comes back as its properties.
        let has = |names: &[&str]| names.iter().all(|name| answer.get_str(name).is_some());
        if has(&["errors", "error_data"]) {
            let (error, listed) = crate::filters::error_of(answer.as_array().unwrap_or_default());
            return error.listed_as(listed);
        }
        if !has(&["data", "headers", "status", "links"]) {
            return Response::new(restore(answer), 200);
        }
        let get = |name: &str| answer.get_str(name);
        let status = get("status").and_then(|status| u16::try_from(status.to_int()).ok());
        // A redirect has no address here.
        let known = |status: &u16| (200..300).contains(status) || (400..600).contains(status);
        let mut links = Vec::new();
        for (rel, of) in get("links").and_then(Value::as_array).unwrap_or_default() {
            for (_, link) in of.as_array().unwrap_or_default() {
                let attributes = link.get_str("attributes").and_then(Value::as_array);
                let mut held = attributes.unwrap_or_default().to_vec();
                let href = link.get_str("href").cloned().unwrap_or_default();
                let rel = String::from_utf8_lossy(&rel.to_php_string()).into_owned();
                let hints = self
                    .hints(&rel, &href)
                    .map(|hints| entry("targetHints", hints));
                held.push(entry("href", href));
                held.extend(hints);
                links.push((rel, Value::Array(held)));
            }
        }
        Response {
            data: restore(get("data").cloned().unwrap_or_default()),
            status: status.filter(known).unwrap_or(self.status),
            links,
            ..self
        }
    }

    /// The `targetHints` of the response's own link of `rel` to `href`.
    fn hints(&self, rel: &str, href: &Value) -> Option<Value> {
        let own =
            |(known, link): &&(String, Value)| known == rel && link.get_str("href") == Some(href);
        let (_, link) = self.links.iter().find(own)?;
        link.get_str("targetHints").cloned()
    }

    /// `is_error()`.
    pub(crate) fn is_error(&self) -> bool {
        self.status >= 400
    }

    /// `get_compact_response_links()`: each `https://api.w.org/` relation
    /// as `wp:` and the curie after them.
    fn compact_links(&self) -> Option<Value> {
        const CURIE: &str = "https://api.w.org/";
        if self.links.is_empty() {
            return None;
        }
        // Each relation once, in the order it first appears, with its links.
        let rels = self
            .links
            .iter()
            .enumerate()
            .filter(|(i, (rel, _))| {
                self.links.iter().position(|(known, _)| known == rel) == Some(*i)
            })
            .map(|(_, (rel, _))| {
                let items = self.links.iter().filter(|(known, _)| known == rel);
                (rel, list(items.map(|(_, link)| link.clone()).collect()))
            });
        let entry = |rel: String, items| (Key::String(rel.into_bytes()), items);
        let (curied, plain): (Vec<_>, Vec<_>) =
            rels.partition(|(rel, _)| rel.strip_prefix(CURIE).is_some_and(|rest| !rest.is_empty()));
        let mut links: Vec<(Key, Value)> = plain
            .into_iter()
            .map(|(rel, items)| entry(rel.clone(), items))
            .collect();
        for (rel, items) in &curied {
            let short = rel.get(CURIE.len()..).unwrap_or_default();
            links.push(entry(format!("wp:{short}"), items.clone()));
        }
        links.extend((!curied.is_empty()).then(|| {
            let curie = object([
                ("name", text("wp")),
                ("href", text("https://api.w.org/{rel}")),
                ("templated", Value::Bool(true)),
            ]);
            (Key::String(b"curies".to_vec()), list(vec![curie]))
        }));
        Some(Value::Array(links))
    }

    /// The data with its links under `_links`, as
    /// `prepare_response_for_collection()` and `response_to_data()` give it.
    pub fn into_data(self) -> Value {
        if let Some(listed) = self.in_list {
            return *listed;
        }
        let links = self.compact_links();
        let mut data = self.data;
        if let (Some(links), Value::Array(entries)) = (links, &mut data) {
            entries.push((Key::String(b"_links".to_vec()), links));
        }
        data
    }
}

/// A PHP list of `items`.
pub(crate) fn list(items: Vec<Value>) -> Value {
    Value::Array((0..).map(Key::Int).zip(items).collect())
}

/// The headers a page of a collection sends: its total, its pages, and
/// links to the pages either side, made from the request's query and the
/// collection's URL.
pub fn paginate(
    response: &mut Response,
    (total, pages, page): (u64, u64, u64),
    query: &[(Key, Value)],
    collection: &str,
) {
    paginate_at(response, (total, pages, to_i64(page)), query, collection);
}

/// [`paginate`] for a page PHP holds in an integer, which is negative where
/// an offset's page overflowed.
pub fn paginate_at(
    response: &mut Response,
    (total, pages, page): (u64, u64, i64),
    query: &[(Key, Value)],
    collection: &str,
) {
    let prev = page.saturating_sub(1).min(to_i64(pages));
    pages_linked(response, (total, pages, page), prev, query, collection);
}

/// A PHP integer of a count or page, at most the largest integer.
pub(crate) fn to_i64(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// [`paginate_at`] with `prev` as the page before, which the search route
/// does not hold to the last page.
pub(crate) fn pages_linked(
    response: &mut Response,
    (total, pages, page): (u64, u64, i64),
    prev: i64,
    query: &[(Key, Value)],
    collection: &str,
) {
    response.header("X-WP-Total", &total.to_string());
    response.header("X-WP-TotalPages", &pages.to_string());
    let query = urlencode_deep(Value::Array(query.to_vec()));
    let base = add_query_values(query.as_array().unwrap_or_default(), collection.as_bytes());
    let last = to_i64(pages);
    let links: Vec<String> = [
        ("prev", prev, page > 1),
        ("next", page.saturating_add(1), page < last),
    ]
    .into_iter()
    .filter(|(_, _, shown)| *shown)
    .map(|(rel, to, _)| {
        let to = to.to_string();
        let link = add_query_arg(&[(b"page", Some(to.as_bytes()))], &base);
        format!("<{}>; rel=\"{rel}\"", String::from_utf8_lossy(&link))
    })
    .collect();
    // `link_header()` joins a response's links in one header.
    if !links.is_empty() {
        response.header("Link", &links.join(", "));
    }
}

#[cfg(test)]
mod tests;
