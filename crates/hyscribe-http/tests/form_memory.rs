// SPDX-License-Identifier: AGPL-3.0-or-later

//! The memory a `multipart/form-data` body takes once it is read into
//! `$_POST` and `$_FILES`, as the kernel counts it. Alone in its binary, as
//! the peak is the whole process's.

#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use hyscribe_http::fuzzing::multipart_form;

/// The most memory the process has held, in bytes.
fn peak() -> usize {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find_map(|line| line.strip_prefix("VmHWM:"));
    let kib = line.unwrap().trim().trim_end_matches(" kB");
    kib.parse::<usize>().unwrap() << 10
}

/// A body of one part with `headers`, and `value` after them.
fn body(headers: &str, value: &[u8]) -> Vec<u8> {
    [
        b"--B\r\n",
        headers.as_bytes(),
        b"\r\n\r\n",
        value,
        b"\r\n--B--",
    ]
    .concat()
}

#[test]
fn a_large_body_takes_little_more_than_itself() {
    const LARGE: usize = 60 << 20;
    let spaces = " ".repeat(LARGE);
    let named = |name: &str| format!("Content-Disposition: form-data; name=\"{name}\"");
    let file = |name: &str| format!("{}; filename=\"a.txt\"", named(name));
    let bodies = [
        body(&named("a"), spaces.as_bytes()),
        body(&named(&spaces), b""),
        body(&file(&spaces), b""),
        body(&file("a"), spaces.as_bytes()),
        body(&format!("{}{}", named("a"), ";=".repeat(LARGE / 2)), b""),
        // The most that is read: a form of PHP's default `post_max_size`.
        body(&named("a"), &vec![b' '; (8 << 20) - 1]),
        body(&file(&"n".repeat(8 << 19)), b""),
    ];
    // The peak starts over from what the bodies take.
    std::fs::write("/proc/self/clear_refs", "5").unwrap();
    let before = peak();
    for body in &bodies {
        if let Some(form) = multipart_form(body, b"B") {
            drop(form.post());
            drop(form.files(64 << 20));
        }
    }
    let took = peak() - before;
    assert!(took < LARGE, "{} MiB", took >> 20);
}
