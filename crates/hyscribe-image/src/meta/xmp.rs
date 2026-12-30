// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_get_image_alttext()`: the XMP packet of a file read as PHP's
//! `DOMDocument::loadXML()` reads it, and the alternative text of
//! `Iptc4xmpCore:AltTextAccessibility` for the site's locale. No entity or
//! document type is read, nesting stops at the reader's depth and the
//! packet at [`MAX_XMP`] bytes; a packet whose reading by libxml cannot be
//! told is [`Unported`].

use hyscribe_render::xml::{Error, Event, NAMESPACE_XML, Name, Parser};

use super::Unported;

/// The most of a packet read; libxml refuses text nodes of 10 MB.
const MAX_XMP: usize = 8_000_000;

/// The longest element or attribute name read; libxml stops at 50000.
const MAX_NAME: usize = 1000;

const NS_XMPMETA: &[u8] = b"adobe:ns:meta/";
const NS_RDF: &[u8] = b"http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const NS_IPTC: &[u8] = b"http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/";

enum Child {
    Element(usize),
    Text(Vec<u8>),
}

/// What a walk of the tree still has to read.
enum Item<'a> {
    Element(usize),
    Text(&'a [u8]),
}

/// The prefixes WordPress registers for its XPath, in this order.
const PREFIXES: [&[u8]; 3] = [b"x", b"rdf", b"Iptc4xmpCore"];

/// The namespaces they stand for until the document binds them itself.
const REGISTERED: [&[u8]; 3] = [NS_XMPMETA, NS_RDF, NS_IPTC];

struct Element {
    parent: Option<usize>,
    /// What the element binds of [`PREFIXES`].
    declared: [Option<Vec<u8>>; 3],
    name: Name,
    attributes: Vec<(Name, Vec<u8>)>,
    children: Vec<Child>,
}

/// The first position of `needle` in `hay`.
fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Whether libxml takes every character of `text`.
fn xml_chars(text: &[u8]) -> bool {
    std::str::from_utf8(text).is_ok_and(|text| {
        text.chars().all(|c| {
            matches!(c, '\t' | '\n' | '\r' | ' '..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..)
        })
    })
}

/// Whether every name is one libxml takes, by its ASCII characters: it
/// starts with a letter or `_`, and goes on with those, digits, `-` and `.`.
fn names_ok(name: &Name, attributes: &[(Name, Vec<u8>)]) -> bool {
    let ok = |local: &[u8]| {
        local
            .first()
            .is_some_and(|&b| b.is_ascii_alphabetic() || b == b'_' || b >= 0x80)
            && local.iter().all(|&b| {
                b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':') || b >= 0x80
            })
    };
    ok(&name.local) && attributes.iter().all(|(n, _)| ok(&n.local))
}

/// The tree of `xmp`, or `None` where `loadXML()` gives false.
fn parse(xmp: &[u8]) -> Result<Option<Vec<Element>>, Unported> {
    if !xml_chars(xmp) {
        return Ok(None);
    }
    let mut parser = Parser::new(xmp, false);
    let mut elements: Vec<Element> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    loop {
        match parser.read() {
            Ok(Event::Start { name, attributes }) => {
                let long = name.local.len() > MAX_NAME
                    || attributes.iter().any(|(n, _)| n.local.len() > MAX_NAME);
                if long {
                    return Err(Unported);
                }
                if !names_ok(&name, &attributes) {
                    return Ok(None);
                }
                let mut declared: [Option<Vec<u8>>; 3] = Default::default();
                for (prefix, uri) in parser.declared() {
                    // libxml's own prefixes and empty namespaces are read
                    // in ways the reader does not follow.
                    let own = prefix == b"xml" && uri == NAMESPACE_XML;
                    if !own && matches!(prefix.as_slice(), b"xml" | b"xmlns")
                        || uri == NAMESPACE_XML && !own
                        || uri.is_empty() && PREFIXES.contains(&prefix.as_slice())
                    {
                        return Err(Unported);
                    }
                    let place = PREFIXES.iter().position(|p| *p == prefix);
                    if let Some(slot) = place.and_then(|place| declared.get_mut(place)) {
                        *slot = Some(uri);
                    }
                }
                let at = elements.len();
                if let Some(&parent) = open.last()
                    && let Some(parent) = elements.get_mut(parent)
                {
                    parent.children.push(Child::Element(at));
                }
                elements.push(Element {
                    parent: open.last().copied(),
                    declared,
                    name,
                    attributes,
                    children: Vec::new(),
                });
                open.push(at);
            }
            Ok(Event::End) => {
                open.pop();
            }
            Ok(Event::Text(text)) => {
                if let Some(parent) = open.last().and_then(|&at| elements.get_mut(at)) {
                    parent.children.push(Child::Text(text));
                }
            }
            // A document type inside the root is an error, with or without a subset.
            Ok(Event::Doctype) => return Ok(None),
            Ok(Event::Eof) => return Ok(Some(elements)),
            Err(Error { message, .. }) => {
                // libxml takes a prefix that is not bound; the reader does not.
                return if message.starts_with("Namespace prefix") {
                    Err(Unported)
                } else {
                    Ok(None)
                };
            }
        }
    }
}

struct Tree(Vec<Element>);

impl Tree {
    fn named(&self, at: usize, namespace: &[u8], local: &[u8]) -> bool {
        self.0
            .get(at)
            .is_some_and(|e| e.name.namespace == namespace && e.name.local == local)
    }

    /// The child elements of `at` named `namespace:local`, in order.
    fn children<'a>(
        &'a self,
        at: usize,
        namespace: &'a [u8],
        local: &'a [u8],
    ) -> impl Iterator<Item = usize> + 'a {
        let children = self.0.get(at).map(|e| e.children.as_slice());
        children
            .unwrap_or_default()
            .iter()
            .filter_map(|child| match child {
                Child::Element(at) => Some(*at),
                Child::Text(_) => None,
            })
            .filter(move |&child| self.named(child, namespace, local))
    }

    /// XPath's `string()` of an element: its text and its descendants',
    /// in document order.
    fn text(&self, at: usize) -> Vec<u8> {
        let mut out = Vec::new();
        let mut stack = vec![Item::Element(at)];
        while let Some(item) = stack.pop() {
            match item {
                Item::Text(text) => out.extend_from_slice(text),
                Item::Element(at) => {
                    let children = self.0.get(at).map(|e| e.children.as_slice());
                    stack.extend(children.unwrap_or_default().iter().rev().map(|c| match c {
                        Child::Element(inner) => Item::Element(*inner),
                        Child::Text(text) => Item::Text(text),
                    }));
                }
            }
        }
        out
    }

    /// The namespaces of [`PREFIXES`] in the XPath of `at` as the context
    /// node: PHP registers the prefixes in scope there over WordPress's.
    fn scope(&self, at: usize) -> [&[u8]; 3] {
        let mut found: [Option<&[u8]>; 3] = [None; 3];
        let mut next = Some(at);
        while let Some(at) = next
            && let Some(element) = self.0.get(at)
        {
            for (slot, uri) in found.iter_mut().zip(&element.declared) {
                if slot.is_none() {
                    *slot = uri.as_deref();
                }
            }
            next = element.parent;
        }
        let mut scope = REGISTERED;
        for (slot, own) in scope.iter_mut().zip(found) {
            *slot = own.unwrap_or(slot);
        }
        scope
    }

    /// The value of the attribute `namespace:local` of `at`.
    fn attribute(&self, at: usize, namespace: &[u8], local: &[u8]) -> Option<&[u8]> {
        let element = self.0.get(at)?;
        element
            .attributes
            .iter()
            .find(|(n, _)| n.namespace == namespace && n.local == local)
            .map(|(_, value)| value.as_slice())
    }

    /// `string( rdf:Alt/rdf:li[ @xml:lang = 'lang' ] )` of `node`.
    fn alternative(&self, node: usize, rdf: &[u8], lang: &[u8]) -> Vec<u8> {
        self.children(node, rdf, b"Alt")
            .flat_map(|alt| self.children(alt, rdf, b"li"))
            .find(|&li| self.attribute(li, NAMESPACE_XML, b"lang") == Some(lang))
            .map(|li| self.text(li))
            .unwrap_or_default()
    }
}

/// PHP's truth of a string: not empty and not "0".
fn truthy(text: &[u8]) -> bool {
    !text.is_empty() && text != b"0"
}

/// `wp_get_image_alttext( $file )` of the file `b` for the site's `locale`.
pub(super) fn alt_text(b: &[u8], locale: &[u8]) -> Result<Vec<u8>, Unported> {
    let (Some(start), Some(end)) = (find(b, b"<x:xmpmeta"), find(b, b"</x:xmpmeta>")) else {
        return Ok(Vec::new());
    };
    // A packet that ends before it starts is cut by PHP from the other end.
    let Some(xmp) = b.get(start..end + 12).filter(|_| end >= start) else {
        return Err(Unported);
    };
    // An XML declaration inside the packet is an error PHP reports.
    let declaration = xmp.windows(6).any(|w| {
        w.get(..5)
            .is_some_and(|head| head.eq_ignore_ascii_case(b"<?xml"))
            && w.get(5)
                .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b'?'))
    });
    if xmp.len() > MAX_XMP || declaration {
        return Err(Unported);
    }
    let Some(elements) = parse(xmp)? else {
        return Ok(Vec::new());
    };
    let tree = Tree(elements);
    // PHP puts the locale into XPath text; other characters than a locale's
    // could end it, so those are not read.
    let plain = |text: &[u8]| {
        text.iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    };
    if !plain(locale) {
        return Err(Unported);
    }
    let [meta, rdf, iptc] = tree.scope(0);
    if !tree.named(0, meta, b"xmpmeta") {
        return Ok(Vec::new());
    }
    let node = tree
        .children(0, rdf, b"RDF")
        .flat_map(|root| tree.children(root, rdf, b"Description"))
        .flat_map(|description| tree.children(description, iptc, b"AltTextAccessibility"))
        .next();
    let Some(node) = node else {
        return Ok(Vec::new());
    };
    let rdf = tree.scope(node).get(1).copied().unwrap_or(NS_RDF);
    let short = locale.get(..2).unwrap_or(locale);
    for lang in [locale, short] {
        let alt = tree.alternative(node, rdf, lang);
        if truthy(&alt) {
            return Ok(alt);
        }
    }
    // The last choice is what PHP returns, falsy or not.
    Ok(tree.alternative(node, rdf, b"x-default"))
}

#[cfg(test)]
mod tests;
