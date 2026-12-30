// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_get_loading_optimization_attributes()`, with the request's content
//! media count and high priority flag, which every image of the request
//! shares.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

use hyscribe_model::hooks::{apply_filters, apply_filters_taking_any, has_filter};
use hyscribe_phpser::{Key, Value, is_empty_string};

pub(crate) const PRE: &str = "pre_wp_get_loading_optimization_attributes";
pub(crate) const POST: &str = "wp_get_loading_optimization_attributes";
pub(crate) const LAZY: &str = "wp_lazy_loading_enabled";

pub(crate) fn optimization_filters() -> bool {
    has_filter(PRE) || has_filter(POST)
}

/// Where in the request a block renders, and the counts so far.
#[derive(Clone, Default)]
pub(crate) struct Loading {
    /// `in_the_loop() && is_main_query()`: true through a singular
    /// template, which runs in the main loop, and in a post template that
    /// inherits the main query.
    pub(crate) in_the_loop: bool,
    /// `doing_filter( 'the_content' )`.
    pub(crate) in_the_content: bool,
    /// `doing_filter( 'widget_block_content' )`: a block widget's content.
    pub(crate) in_widget_block_content: bool,
    /// `doing_filter( 'widget_text_content' )`: a visual Text widget's text.
    pub(crate) in_widget_text_content: bool,
    /// The context `template_part_header`, whose elements count as in the
    /// viewport.
    pub(crate) in_header: bool,
    pub(crate) in_shortcode: bool,
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    /// `wp_increase_content_media_count( 0 )`.
    media_count: AtomicU64,
    /// `! wp_high_priority_element_flag()`.
    high_priority_taken: AtomicBool,
    omit_threshold: OnceLock<u64>,
}

/// The filter a `$context` of `wp_get_loading_optimization_attributes()`
/// names, if any. While a filter runs, only its own context gets loading
/// attributes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Filter<'a> {
    Template,
    Part(&'a [u8]),
    Other(&'static str),
    /// A context of no filter, such as `wp_get_attachment_image`.
    None,
    /// `the_content`.
    Content,
    /// `widget_block_content`.
    WidgetBlock,
    /// `widget_text_content`, which renders no blocks or shortcodes, so no
    /// image of another context is made inside it and [`Loading`] needs no
    /// flag for it.
    WidgetText,
}

impl Filter<'_> {
    pub(crate) fn context(self) -> Value {
        let name = match self {
            Self::Template => "template",
            Self::Part(area) => return Value::String([&b"template_part_"[..], area].concat()),
            Self::Other(name) => name,
            Self::None => "wp_get_attachment_image",
            Self::Content => "the_content",
            Self::WidgetBlock => "widget_block_content",
            Self::WidgetText => "widget_text_content",
        };
        Value::String(name.as_bytes().to_vec())
    }

    pub(crate) fn lazy(self, tag: &str) -> bool {
        !apply_filters_taking_any(LAZY, Value::Bool(true), || {
            vec![Value::String(tag.as_bytes().to_vec()), self.context()]
        })
        .is_empty()
    }
}

/// The attributes `wp_get_loading_optimization_attributes()` adds.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Optimization {
    pub(crate) loading: Option<&'static str>,
    pub(crate) fetchpriority: Option<&'static str>,
    pub(crate) decoding: Option<&'static str>,
    answer: Option<Vec<(&'static str, Vec<u8>)>>,
}

impl Optimization {
    pub(crate) fn overridden(&self) -> bool {
        self.answer.is_some()
    }

    fn defaults(&self) -> [(&'static str, Option<&str>); 3] {
        [
            ("decoding", self.decoding),
            ("fetchpriority", self.fetchpriority),
            ("loading", self.loading),
        ]
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&'static str, &[u8])> {
        let defaults = self.defaults();
        let answer = self.answer.as_deref().unwrap_or_default();
        answer
            .iter()
            .map(|(name, value)| (*name, value.as_slice()))
            .chain(
                defaults
                    .into_iter()
                    .filter_map(|(name, value)| Some((name, value?.as_bytes()))),
            )
    }

    pub(crate) fn get(&self, name: &str) -> Option<&[u8]> {
        self.iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value)
            .filter(|value| !is_empty_string(value))
    }

    fn from_answer(value: Value) -> Option<Self> {
        let Value::Array(entries) = value else {
            return None;
        };
        if entries.len() > 64 {
            return None;
        }
        let mut answer = Vec::new();
        for (key, value) in entries {
            let Key::String(key) = key else {
                continue;
            };
            let name = match key.as_slice() {
                b"decoding" => "decoding",
                b"fetchpriority" => "fetchpriority",
                b"loading" => "loading",
                _ => continue,
            };
            let text = match value {
                Value::Array(_) | Value::Object { .. } => return None,
                Value::String(text) => text,
                other => other.to_php_string(),
            };
            if text.len() > 1024 {
                return None;
            }
            answer.push((name, text));
        }
        Some(Self {
            answer: Some(answer),
            ..Self::default()
        })
    }
}

/// The attributes an element has already, as `wp_get_loading_optimization_attributes()`
/// reads them: a width or height only counts when both are known.
#[derive(Default)]
pub(crate) struct Given<'a> {
    pub(crate) width: Option<i64>,
    pub(crate) height: Option<i64>,
    pub(crate) loading: Option<&'a [u8]>,
    pub(crate) fetchpriority: Option<&'a [u8]>,
}

impl Loading {
    pub(crate) fn in_the_loop(in_the_loop: bool) -> Loading {
        Loading {
            in_the_loop,
            ..Loading::default()
        }
    }

    /// No counts, in `the_content`'s filter or not.
    pub(crate) fn in_the_content(in_the_content: bool) -> Loading {
        Loading {
            in_the_content,
            ..Loading::default()
        }
    }

    /// The request's counts in the context `template_part_<area>`.
    pub(crate) fn in_area(&self, area: &[u8]) -> Loading {
        Loading {
            in_header: area == b"header",
            ..self.clone()
        }
    }

    /// `wp_get_loading_optimization_attributes( 'img', $attr, $context )`
    /// for an image with a width and height and none of `loading`,
    /// `fetchpriority` or `decoding` given, in a context that is neither
    /// the header nor a filter's.
    pub(crate) fn img(&self, width: i64, height: i64) -> Optimization {
        let given = Given {
            width: Some(width),
            height: Some(height),
            ..Given::default()
        };
        self.optimization(true, &given, Filter::Other("get_avatar"))
    }

    pub(crate) fn filtered(
        &self,
        img: bool,
        given: &Given<'_>,
        filter: Filter<'_>,
        original: impl Fn() -> Value,
    ) -> Optimization {
        let tag = if img { "img" } else { "iframe" };
        let args = |attr| {
            vec![
                Value::String(tag.as_bytes().to_vec()),
                attr,
                filter.context(),
            ]
        };
        let attributes = has_filter(PRE).then(&original);
        if let Some(attr) = &attributes {
            let answer = apply_filters_taking_any(PRE, Value::Bool(false), || args(attr.clone()));
            if let Some(early) = Optimization::from_answer(answer) {
                return early;
            }
        }
        let made = self.optimization(img, given, filter);
        if !has_filter(POST) {
            return made;
        }
        let attr = attributes.unwrap_or_else(original);
        let entries = made.iter().map(|(name, value)| {
            let given = attr.get_str(name).filter(|v| **v != Value::Null);
            let value = match (name, given) {
                ("decoding", Some(given)) => given.clone(),
                _ => Value::String(value.to_vec()),
            };
            (Key::String(name.as_bytes().to_vec()), value)
        });
        let value = Value::Array(entries.collect());
        let answer = apply_filters_taking_any(POST, value, || args(attr));
        Optimization::from_answer(answer).unwrap_or(made)
    }

    /// `wp_get_loading_optimization_attributes()` for an `img` or, when
    /// `img` is false, an `iframe`, in the context of `filter`: inside
    /// `the_content` or `widget_block_content`, an element of another
    /// context gets nothing.
    fn optimization(&self, img: bool, given: &Given<'_>, filter: Filter<'_>) -> Optimization {
        let mut attributes = Optimization::default();
        if filter == Filter::Template
            || (self.in_the_content && filter != Filter::Content)
            || (self.in_widget_block_content && filter != Filter::WidgetBlock)
            || (self.in_widget_text_content && filter != Filter::WidgetText)
        {
            return attributes;
        }
        if img {
            attributes.decoding = Some("async");
        }
        let (Some(width), Some(height)) = (given.width, given.height) else {
            return attributes;
        };
        let mut in_viewport = given.loading.map(|loading| loading != b"lazy");
        let low = given.fetchpriority == Some(b"low");
        match given.fetchpriority {
            Some(b"high") => {
                attributes.fetchpriority = Some("high");
                if in_viewport != Some(false) {
                    in_viewport = Some(true);
                }
            }
            Some(b"low") => {
                attributes.fetchpriority = Some("low");
                in_viewport = Some(false);
            }
            Some(b"auto") => attributes.fetchpriority = Some("auto"),
            _ => {}
        }
        let mut counted = false;
        let mut counted_when_large = false;
        if in_viewport.is_none() && self.in_header {
            in_viewport = Some(true);
            counted_when_large = true;
        } else if in_viewport.is_none() && self.in_the_loop {
            // wp_omit_loading_attr_threshold()
            let count = self.shared.media_count.load(Relaxed);
            let threshold = &self.shared.omit_threshold;
            let omit = threshold.get().copied().unwrap_or_else(|| {
                let answer = apply_filters("wp_omit_loading_attr_threshold", 3i64, &[]);
                let omit = u64::try_from(answer).unwrap_or_default();
                let _ = threshold.set(omit);
                omit
            });
            in_viewport = Some(count < omit);
            counted = true;
        }
        let large = || {
            width.saturating_mul(height)
                >= apply_filters("wp_min_priority_img_pixels", 50_000i64, &[])
        };
        if in_viewport == Some(true) && img {
            match given.fetchpriority {
                Some(b"auto") | None => {
                    let flag = &self.shared.high_priority_taken;
                    if !flag.load(Relaxed) && large() {
                        if given.fetchpriority.is_none() {
                            attributes.fetchpriority = Some("high");
                        }
                        flag.store(true, Relaxed);
                    }
                }
                Some(b"high") => self.shared.high_priority_taken.store(true, Relaxed),
                _ => {}
            }
        } else if in_viewport != Some(true)
            && !low
            && filter.lazy(if img { "img" } else { "iframe" })
        {
            attributes.loading = Some("lazy");
        }
        if given.fetchpriority != Some(b"auto") && (counted || counted_when_large && large()) {
            self.shared.media_count.fetch_add(1, Relaxed);
        }
        attributes
    }
}

#[cfg(test)]
mod tests;
