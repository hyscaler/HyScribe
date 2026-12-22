// SPDX-License-Identifier: AGPL-3.0-or-later

//! `Walker::walk()` of a menu's items or of the posts and terms to add, on
//! a stack of its own: a menu has no depth limit.

use super::Item;

/// What the walker prints next.
#[derive(Debug)]
pub(super) enum Step<'a> {
    /// `start_el()` of the item at this depth.
    Start(&'a Item, usize),
    /// `start_lvl()` below an item of this depth.
    Open(usize),
    /// `end_lvl()`.
    Close(usize),
    /// `end_el()`.
    End,
}

/// The items under each parent, in the order the parents came up.
type Children<'a> = Vec<(&'a [u8], Vec<&'a Item>)>;

fn under<'a>(children: &mut Children<'a>, item: &'a Item) {
    let parent = &item.node.1[..];
    match children.iter_mut().find(|(known, _)| *known == parent) {
        Some((_, items)) => items.push(item),
        None => children.push((parent, vec![item])),
    }
}

/// The steps of `items`: each top level item with those under it, then the
/// ones whose parent is not among them, flat.
pub(super) fn walk(items: &[Item]) -> Vec<Step<'_>> {
    let top = |item: &Item| hyscribe_phpser::is_empty_string(&item.node.1);
    // Without an item at the top, the first whose parent is not listed is.
    let listed = |parent: &[u8]| items.iter().any(|item| item.node.0 == parent);
    let root = match items.iter().any(top) {
        true => None,
        false => items
            .iter()
            .find(|item| !listed(&item.node.1))
            .or(items.first())
            .map(|root| &root.node.1),
    };
    let mut children = Children::new();
    let mut tops = Vec::new();
    for item in items {
        match root {
            None if top(item) => tops.push(item),
            Some(root) if item.node.1 == *root => tops.push(item),
            _ => under(&mut children, item),
        }
    }
    let mut steps = Vec::new();
    // What is still to print, the next last.
    let mut left: Vec<Step<'_>> = tops.iter().rev().map(|item| Step::Start(item, 0)).collect();
    while let Some(step) = left.pop() {
        if let Step::Start(item, depth) = step {
            left.push(Step::End);
            let id = &item.node.0[..];
            if let Some(at) = children.iter().position(|(parent, _)| *parent == id) {
                let (_, below) = children.remove(at);
                left.push(Step::Close(depth));
                let below = below.into_iter().rev();
                left.extend(below.map(|item| Step::Start(item, depth + 1)));
                left.push(Step::Open(depth));
            }
        }
        steps.push(step);
    }
    for item in children.into_iter().flat_map(|(_, items)| items) {
        steps.extend([Step::Start(item, 0), Step::End]);
    }
    steps
}
