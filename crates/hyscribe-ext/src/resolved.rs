// SPDX-License-Identifier: AGPL-3.0-or-later

//! The post types and taxonomies of a request, as PHP's globals hold them
//! once every plugin registered its own: each registration in its order,
//! past the filters of its arguments, a later one of a name in the earlier's
//! place. A type keeps the features and the taxonomies its earlier
//! registrations gave it, as `$_wp_post_type_features` and a taxonomy's
//! `object_type` are not the type's; a taxonomy registered again is new.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use hyscribe_phpser::{Key, Value, json_encode, lookup};

use crate::calls::{CORE_TAXONOMIES, own_taxonomy_of, registration_args};
use crate::extension::{Extension, Taxonomy};
use crate::supports::{self, Change};
use crate::{Grants, OwnStatus, OwnType, Rewritten};

/// What an extension registered at one point of its `init`.
pub(crate) enum Event<'a> {
    PostType(&'a str, &'a Value),
    Taxonomy(&'a Taxonomy),
    /// `add_post_type_support()` or `remove_post_type_support()`.
    Support(&'a str, &'a str, Change),
    Other(Rewritten),
}

/// The arguments the filters left registrations with, by the extension's
/// place and the event's.
pub(crate) type Filtered = BTreeMap<(usize, usize), Value>;

/// A filter: its hook, the value and the arguments after it.
pub(crate) type Filter<'a> = &'a dyn Fn(&str, Value, &[Value]) -> Value;

#[derive(Debug, Default)]
pub(crate) struct Resolved {
    /// Everything registered that rewrite rules read, a name once.
    pub(crate) list: Vec<Rewritten>,
    types: HashMap<String, usize>,
    /// Each taxonomy's place and the extension that registered it last.
    taxonomies: HashMap<String, (usize, usize)>,
    /// Core's taxonomies and the types linked to them, in the order linked.
    pub(crate) core_links: Vec<(String, String)>,
}

/// Whether `hook` filters the arguments of a post type (true) or a taxonomy
/// (false) being registered.
pub(crate) fn registration_filter(hook: &str) -> Option<bool> {
    let named = hook.strip_prefix("register_")?;
    match named {
        "post_type_args" => Some(true),
        "taxonomy_args" => Some(false),
        _ if named.ends_with("_post_type_args") => Some(true),
        _ if named.ends_with("_taxonomy_args") => Some(false),
        _ => None,
    }
}

fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn texts<'a>(texts: impl IntoIterator<Item = &'a String>) -> Value {
    let texts = texts.into_iter().zip(0..);
    Value::Array(texts.map(|(name, n)| (Key::Int(n), text(name))).collect())
}

/// The arguments of a registration of `name` past its filters: the general
/// one, then the name's own. An answer that `init` would have been refused
/// changes nothing.
fn filtered(filter: Filter<'_>, kind: &str, name: &str, args: &Value, more: &[Value]) -> Value {
    let hooks = [
        format!("register_{kind}_args"),
        format!("register_{name}_{kind}_args"),
    ];
    let mut given = args.clone();
    for hook in hooks {
        let answer = filter(&hook, given.clone(), more);
        let json = json_encode(&answer).unwrap_or_default();
        let fits = std::str::from_utf8(&json).is_ok_and(|json| registration_args(json, "").is_ok());
        if answer.as_array().is_some() && fits {
            given = answer;
        }
    }
    given
}

/// What `filter` answers for each registration of `running`.
pub(crate) fn filter_all(running: &[(usize, Arc<Extension>)], filter: Filter<'_>) -> Filtered {
    let mut all = Filtered::new();
    for (ext, extension) in running {
        for (n, event) in extension.events().enumerate() {
            let args = match event {
                Event::PostType(name, args) => {
                    filtered(filter, "post_type", name, args, &[text(name)])
                }
                Event::Taxonomy(taxonomy) => {
                    let more = [text(&taxonomy.name), texts(&taxonomy.object_types)];
                    filtered(filter, "taxonomy", &taxonomy.name, &taxonomy.args, &more)
                }
                Event::Support(..) | Event::Other(_) => continue,
            };
            all.insert((*ext, n), args);
        }
    }
    all
}

impl Resolved {
    /// The registrations of `running`, in load order, with the arguments
    /// `filtered` holds.
    pub(crate) fn over(running: &[(usize, Arc<Extension>)], filtered: &Filtered) -> Resolved {
        let mut resolved = Resolved::default();
        for (ext, extension) in running {
            for (n, event) in extension.events().enumerate() {
                let args = filtered.get(&(*ext, n)).cloned();
                resolved.take((*ext, &extension.grants), event, args);
            }
        }
        resolved
    }

    /// One registration by the extension at `ext`, which holds `grants`, with
    /// the arguments its filters left where they were asked.
    fn take(&mut self, (ext, grants): (usize, &Grants), event: Event<'_>, args: Option<Value>) {
        match event {
            Event::PostType(name, given) => {
                self.post_type(grants, name, args.unwrap_or_else(|| given.clone()));
            }
            Event::Taxonomy(taxonomy) => {
                let mut taxonomy = taxonomy.clone();
                taxonomy.args = args.unwrap_or(taxonomy.args);
                self.taxonomy(ext, taxonomy);
            }
            Event::Support(name, feature, change) => {
                if let Some(args) = self.type_args_mut(name)
                    && let Ok(changed) = supports::changed(args, feature, change)
                {
                    *args = changed;
                }
            }
            Event::Other(other) => self.list.push(other),
        }
    }

    /// `register_post_type( $name, $args )` of an extension holding `grants`,
    /// which links the type only to a taxonomy it may register itself.
    fn post_type(&mut self, grants: &Grants, name: &str, mut args: Value) {
        let named = args.as_array().and_then(|args| lookup(args, "taxonomies"));
        let named = named.and_then(Value::as_array).unwrap_or_default();
        let named: Vec<String> = named
            .iter()
            .map(|(_, name)| String::from_utf8_lossy(&name.to_php_string()).into_owned())
            .collect();
        for taxonomy in &named {
            if grants.taxonomy(taxonomy).is_ok()
                && let Some(linked) = self.taxonomy_mut(taxonomy)
                && linked.object_types.iter().all(|linked| linked != name)
            {
                linked.object_types.push(name.to_string());
            }
        }
        // Core's taxonomies are not in the list, so the argument keeps them.
        let mut core: Vec<String> = named;
        core.retain(|name| CORE_TAXONOMIES.contains(&name.as_str()));
        let links = core.iter().map(|core| (core.clone(), name.to_string()));
        self.core_links.extend(links);
        match self.type_args_mut(name) {
            Some(earlier) => {
                let kept = earlier
                    .as_array()
                    .and_then(|args| lookup(args, "taxonomies"));
                let kept = kept.and_then(Value::as_array).unwrap_or_default().iter();
                let kept = kept.map(|(_, name)| name.to_php_string());
                let mut all: Vec<String> = kept
                    .map(|name| String::from_utf8_lossy(&name).into_owned())
                    .collect();
                core.retain(|name| !all.contains(name));
                all.append(&mut core);
                args = supports::united(earlier, &args);
                *earlier = with_taxonomies(args, &all);
            }
            None => {
                self.types.insert(name.to_string(), self.list.len());
                let args = with_taxonomies(args, &core);
                self.list.push(Rewritten::PostType(name.to_string(), args));
            }
        }
    }

    /// `register_taxonomy()`, by the extension at `ext`.
    fn taxonomy(&mut self, ext: usize, taxonomy: Taxonomy) {
        let place = self.taxonomies.get(&taxonomy.name).map(|(at, _)| *at);
        let at = place.unwrap_or(self.list.len());
        self.taxonomies.insert(taxonomy.name.clone(), (at, ext));
        match self.list.get_mut(at) {
            Some(earlier) => *earlier = Rewritten::Taxonomy(taxonomy),
            None => self.list.push(Rewritten::Taxonomy(taxonomy)),
        }
    }

    fn type_args_mut(&mut self, name: &str) -> Option<&mut Value> {
        match self.list.get_mut(*self.types.get(name)?)? {
            Rewritten::PostType(_, args) => Some(args),
            _ => None,
        }
    }

    fn taxonomy_mut(&mut self, name: &str) -> Option<&mut Taxonomy> {
        match self.list.get_mut(self.taxonomies.get(name)?.0)? {
            Rewritten::Taxonomy(taxonomy) => Some(taxonomy),
            _ => None,
        }
    }

    /// The post types, with their arguments.
    pub(crate) fn post_types(&self) -> impl Iterator<Item = (&String, &Value)> {
        self.list.iter().filter_map(|registered| match registered {
            Rewritten::PostType(name, args) => Some((name, args)),
            _ => None,
        })
    }

    pub(crate) fn taxonomies(&self) -> impl Iterator<Item = &Taxonomy> {
        self.list.iter().filter_map(|registered| match registered {
            Rewritten::Taxonomy(taxonomy) => Some(taxonomy),
            _ => None,
        })
    }

    /// The taxonomy `name` and the extension that registered it last.
    pub(crate) fn owned_taxonomy(&self, name: &str) -> Option<(usize, &Taxonomy)> {
        let (at, ext) = *self.taxonomies.get(name)?;
        match self.list.get(at)? {
            Rewritten::Taxonomy(taxonomy) => Some((ext, taxonomy)),
            _ => None,
        }
    }

    /// The post type `name` as its posts' writes read it.
    pub(crate) fn own_type(&self, name: &str, statuses: Vec<OwnStatus>) -> Option<OwnType> {
        let Rewritten::PostType(_, args) = self.list.get(*self.types.get(name)?)? else {
            return None;
        };
        let linked = self.taxonomies();
        let linked = linked.filter(|t| t.object_types.iter().any(|linked| linked == name));
        Some(OwnType {
            name: name.to_string(),
            args: args.clone(),
            taxonomies: linked.map(own_taxonomy_of).collect(),
            statuses,
        })
    }
}

/// `args` with `names` as its `taxonomies`, where it has some or `names` do.
fn with_taxonomies(args: Value, names: &[String]) -> Value {
    let Value::Array(mut entries) = args else {
        return args;
    };
    let key = Key::String(b"taxonomies".to_vec());
    match entries.iter_mut().find(|(held, _)| *held == key) {
        Some(held) => held.1 = texts(names),
        None if names.is_empty() => {}
        None => entries.push((key, texts(names))),
    }
    Value::Array(entries)
}

#[cfg(test)]
mod tests;
