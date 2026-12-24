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

#[cfg(test)]
mod tests {
    use super::*;

    /// The steps of items given by ID and parent.
    fn steps(items: &[(&str, &str)]) -> String {
        let items = items.iter().map(|(id, parent)| Item {
            title: id.as_bytes().to_vec(),
            node: (id.as_bytes().to_vec(), parent.as_bytes().to_vec()),
            ..Item::default()
        });
        let items: Vec<Item> = items.collect();
        let steps = walk(&items).into_iter().map(|step| match step {
            Step::Start(item, depth) => format!("<{}:{depth}", crate::text(&item.title)),
            Step::Open(depth) => format!("({depth}"),
            Step::Close(depth) => format!("){depth}"),
            Step::End => ">".into(),
        });
        steps.collect::<Vec<_>>().join("")
    }

    /// `Walker::walk()`: children under their parent in order, orphans last
    /// and flat, and without an item at the top the root's siblings there.
    #[test]
    fn items_are_walked_as_php_walks_them() {
        assert_eq!(steps(&[]), "");
        let nested = [("1", "0"), ("2", "1"), ("3", "2"), ("4", "1"), ("5", "")];
        assert_eq!(steps(&nested), "<1:0(0<2:1(1<3:2>)1><4:1>)0><5:0>");
        let orphans = [("1", "0"), ("2", "9"), ("3", "2"), ("4", "9")];
        assert_eq!(steps(&orphans), "<1:0><2:0><4:0><3:0>");
        // The root is the first whose parent is not listed, else the first.
        let rootless = [("3", "2"), ("2", "9"), ("4", "9")];
        assert_eq!(steps(&rootless), "<2:0(0<3:1>)0><4:0>");
        assert_eq!(steps(&[("1", "2"), ("2", "1")]), "<1:0(0<2:1>)0>");
    }
}
