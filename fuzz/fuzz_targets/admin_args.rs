// SPDX-License-Identifier: AGPL-3.0-or-later

//! The query strings hs-admin's screens read never panic, and give the
//! screens no more arguments than they have pairs; numbers are read whole.

#![no_main]

use hyscribe_admin::media::{AttachmentArgs, LibraryArgs, NewArgs};
use hyscribe_admin::revisions::RevisionArgs;
use hyscribe_admin::terms::TermEditArgs;
use hyscribe_admin::tools::RequestsArgs;
use hyscribe_admin::{page::query_strings, plugin_install, plugins};
use hyscribe_phpser::parse_str;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let query = String::from_utf8_lossy(data);
    let pairs = query.split('&').count();
    if let Some(args) = query_strings(&query) {
        assert!(args.len() <= pairs);
    }
    if let Some(library) = LibraryArgs::parse(&query) {
        assert!(library.args.len() <= pairs);
    }
    if let Some(attachment) = AttachmentArgs::parse(&query, None) {
        assert!(attachment.post.len() <= query.len() * 3);
    }
    if let Some(args) = plugins::Args::parse(&query) {
        assert!(
            args.status
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        );
    }
    let _ = NewArgs::parse(&query, Some(query.to_string()));
    let _ = plugin_install::Args::parse(&query);
    let _ = RequestsArgs::parse(&query);
    let _ = TermEditArgs::parse(&query, None, &[]);
    let get = parse_str(data);
    let _ = RevisionArgs::read(&|name| get.get_str(name).cloned());
});
