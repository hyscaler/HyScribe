// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::unhex;

use super::*;
use crate::tests::corpus;

const GOLDEN: &str = include_str!("../../tests/golden/fileinfo.tsv");

/// Bytes from hex, where `bb{n}` stands for the byte `bb` n times.
fn decode(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for piece in text.split_inclusive('}') {
        match piece.split_once('{') {
            Some((hex, count)) => {
                let (plain, byte) = hex.split_at(hex.len() - 2);
                out.extend(unhex(plain));
                let count: usize = count.trim_end_matches('}').parse().unwrap();
                out.extend(std::iter::repeat_n(unhex(byte)[0], count));
            }
            None => out.extend(unhex(piece)),
        }
    }
    out
}

/// Every golden file: its name, bytes and PHP's answer.
fn files() -> Vec<(String, Vec<u8>, &'static str)> {
    GOLDEN
        .lines()
        .map(|line| {
            let f: Vec<&str> = line.split('\t').collect();
            match f[0] {
                "corpus" => (f[1].to_string(), corpus(f[1]), f[2]),
                _ => (f[1].to_string(), decode(f[2]), f[3]),
            }
        })
        .collect()
}

/// The types the Compound File Binary samples are read as, with how many
/// of them each: a rule that stops answering, or answers more, shows here
/// as the golden test above guards that every answer is libmagic's.
#[test]
fn reads_compound_files() {
    let mut counts = std::collections::BTreeMap::new();
    for (name, bytes, _) in files() {
        if name.starts_with("cfb-") {
            for mime in finfo_candidates(&bytes).unwrap_or_default() {
                *counts.entry(mime).or_insert(0usize) += 1;
            }
        }
    }
    let counts: Vec<(&str, usize)> = counts.into_iter().collect();
    assert_eq!(counts, COMPOUND, "{counts:?}");
}

/// Samples of the Compound File Binary family, by the type they are read as.
const COMPOUND: [(&str, usize); 13] = [
    ("application/encrypted", 4),
    ("application/msword", 209),
    ("application/quickbooks", 2),
    ("application/vnd.ms-excel", 38),
    ("application/vnd.ms-msi", 11),
    ("application/vnd.ms-office", 99),
    ("application/vnd.ms-outlook", 2),
    ("application/vnd.ms-powerpoint", 18),
    ("application/x-empty", 1),
    ("application/x-hwp", 7),
    ("application/x-msi", 3),
    ("application/x-ole-storage", 13),
    ("application/x-rpt", 2),
];

/// Whenever it answers, libmagic is among the types it gives, and it
/// answers for the families it reads.
#[test]
fn agrees_with_libmagic() {
    let (mut wrong, mut answered, mut total) = (Vec::new(), 0, 0);
    for (name, bytes, mime) in files() {
        total += 1;
        if let Ok(found) = finfo_candidates(&bytes) {
            answered += 1;
            if !found.contains(&mime) {
                wrong.push(format!("{name}: {found:?}, PHP says {mime}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!((answered, total), ANSWERED, "files answered, of all");
}

/// What the golden cannot hold: no bytes, and archives cut or altered
/// where libmagic would answer otherwise.
#[test]
fn leaves_what_it_cannot_tell() {
    assert_eq!(finfo_candidates(b""), Ok(vec!["application/x-empty"]));
    let docx = corpus("sample.docx");
    // A central directory that is not one.
    let mut broken = docx.clone();
    let end = broken.windows(4).rposition(|w| w == b"PK\x05\x06").unwrap();
    let at = usize::try_from(u32::from_le_bytes(
        broken[end + 16..end + 20].try_into().unwrap(),
    ))
    .unwrap();
    broken[at] = b'X';
    assert_eq!(finfo_candidates(&broken), Err(Unported));
    // An end more than a comment's length from the end of the file is not
    // looked for.
    let mut trailing = docx.clone();
    trailing.extend(vec![0; 0xffff + 22]);
    assert_eq!(finfo_candidates(&trailing), Err(Unported));
    let mut near = docx.clone();
    near.extend(vec![0; 0xffff]);
    assert!(finfo_candidates(&near).is_ok());
    // An archive with no end, and an OpenDocument `mimetype` compressed.
    assert_eq!(finfo_candidates(&docx[..docx.len() - 30]), Err(Unported));
    let mut compressed = corpus("sample.odt");
    compressed[8] = 8;
    assert_eq!(finfo_candidates(&compressed), Err(Unported));
    // Its text longer than the file, a name longer than the file, an end
    // with no room for its fields, and a directory with too little to read.
    let mut long = corpus("sample.odt");
    long[22..26].copy_from_slice(&0x00ff_ffffu32.to_le_bytes());
    assert_eq!(finfo_candidates(&long), Err(Unported));
    let mut named = docx.clone();
    let start = usize::try_from(u32::from_le_bytes(
        named[end + 16..end + 20].try_into().unwrap(),
    ))
    .unwrap();
    named[start + 28..start + 30].copy_from_slice(&0xffffu16.to_le_bytes());
    assert_eq!(finfo_candidates(&named), Err(Unported));
    let local = docx[..start].to_vec();
    for room in [4, 9, 11, 13, 19] {
        let cut = [
            local.as_slice(),
            b"PK\x05\x06".as_slice(),
            &[0u8; 20][..room - 4],
        ]
        .concat();
        assert_eq!(finfo_candidates(&cut), Err(Unported), "{room}");
    }
    // Entries cut at each of the three fields that follow their sizes.
    for room in [29, 31, 33] {
        let mut cut = local.clone();
        let mut ending = b"PK\x05\x06\0\0\0\0\x01\0\x01\0\0\0\0\0".to_vec();
        ending.extend(u32::try_from(local.len() + 22).unwrap().to_le_bytes());
        ending.extend([0, 0]);
        cut.extend(ending);
        cut.extend(b"PK\x01\x02");
        cut.resize(local.len() + 22 + room, 0);
        assert_eq!(finfo_candidates(&cut), Err(Unported), "{room}");
    }
}

/// An image header with a size is an image, and one without may be text.
#[test]
fn reads_images_that_have_a_size() {
    let jpeg = corpus("small.jpg");
    assert_eq!(finfo_candidates(&jpeg), Ok(vec!["image/jpeg"]));
    assert_eq!(finfo_candidates(&jpeg[..4]), Err(Unported));
}

/// How many golden files are answered, of how many: every family the
/// reader knows, so a rule that stops answering shows here.
const ANSWERED: (usize, usize) = (2630, 4668);

/// Text is read up to the limit libmagic reads, and no further.
#[test]
fn reads_text_up_to_the_limit() {
    let words = b"Plain words. ".repeat(LIMIT / 13 + 1);
    assert_eq!(finfo_candidates(&words[..LIMIT]), Ok(vec!["text/plain"]));
    assert_eq!(finfo_candidates(&words[..LIMIT + 1]), Err(Unported));
}

/// HTML a file opens with, as libmagic's tests take it, is `text/html`, and
/// a script naming Node.js on its first line `application/javascript`;
/// what another test of libmagic would take first, or its tests would not
/// take, is left. The golden holds each of these shapes.
#[test]
fn reads_html_and_node_scripts() {
    let types = |bytes: &[u8]| finfo_candidates(bytes);
    for html in [
        &b"<!DOCTYPE html>\n<p>x</p>\n"[..],
        b"<!doctype\thtml5>",
        b"\xEF\xBB\xBF\r\n <HTML lang=en>\n",
        b"<HEAD>\n",
        b"<Title\t>",
        b"<script\r>",
        b"<style >\n",
        b"<table>",
        b"<a href=\"x\">y</a>\n",
        b"<A\n HREF=x>",
        b"<ahref=x>",
    ] {
        let found = types(html);
        assert_eq!(
            found,
            Ok(vec!["text/html"]),
            "{}",
            String::from_utf8_lossy(html)
        );
    }
    for other in [
        &b"<html/>\n"[..],
        b"<html",
        b"<htmlx>",
        b"<body>\n",
        b"<!doctypehtml>",
        b"<! doctype html>",
        b"<!doctype xhtml>",
        b"<a href>",
        b"<a class=c href=x>",
        b"<a\r\nhref=x>",
        b"<a",
        // Some openers win over the PDF test, others lose to it.
        b"<html>\n%PDF-1.4\n",
        b"x <html>\n",
        b"<html>\n<svg></svg>\n",
        b"<html>\n<!DOCTYPE SVG>\n",
        b"<head>\n%PDF-1.4\n",
        b"<script>\nmodule.exports = {};\n</script>\n",
        b"<script>\nvar a = require(\"x\");\n</script>\n",
        b"<html>\n  import x from \"y\";\n",
        b"<html>\n#!/bin/sh\n",
        b"<html>\xFF",
        b"<html>\x01",
    ] {
        assert_eq!(
            types(other),
            Err(Unported),
            "{}",
            String::from_utf8_lossy(other)
        );
    }
    // libmagic searches the first 4,096 bytes for an opener; one that
    // would not fit whole is left.
    let gap = |blanks: usize| [&b"\n".repeat(blanks)[..], b"<html>\n"].concat();
    assert_eq!(types(&gap(4000)), Ok(vec!["text/html"]));
    assert_eq!(types(&gap(4090)), Err(Unported));
    for node in [
        &b"#!/usr/bin/env node\nconsole.log( 1 );\n"[..],
        b"#!/usr/bin/node\n",
        b"#!/usr/bin/nodejs\nx\n",
        b"#!/usr/bin/env nodejs\nx\n",
    ] {
        assert_eq!(types(node), Ok(vec!["application/javascript"]));
    }
    for other in [
        &b"#!/usr/bin/env deno\nx\n"[..],
        b"#!/usr/bin/env node\r\nx\n",
        b"#!/usr/bin/env node",
        b"#!/usr/bin/env node\n\x01",
        b"\"use strict\";\n",
        b"'use strict';\n",
        b"Notes.\nimport x from \"y\";\n",
        b"export default 1;\n",
        b"x = require(\"x\");\n",
        b"x = jQuery(a);\n",
    ] {
        assert_eq!(
            types(other),
            Err(Unported),
            "{}",
            String::from_utf8_lossy(other)
        );
    }
}

/// What the golden holds that this reads, by file, for the types the
/// default allowed list takes.
#[test]
fn reads_what_wordpress_uploads() {
    for (name, mime) in [
        ("plain.txt", "text/plain"),
        ("commas.txt", "text/csv"),
        ("words.csv", "text/csv"),
        ("captions.vtt", "text/vtt"),
        ("event.ics", "text/calendar"),
        ("sample.pdf", "application/pdf"),
        ("sample.doc", "application/msword"),
        ("sample.xls", "application/vnd.ms-excel"),
        ("sample.ppt", "application/vnd.ms-powerpoint"),
        ("sample.rtf", "text/rtf"),
        ("sample.zip", "application/zip"),
        ("sample.tar", "application/x-tar"),
        ("sample.gz", "application/gzip"),
        ("sample.odt", "application/vnd.oasis.opendocument.text"),
        (
            "sample.ods",
            "application/vnd.oasis.opendocument.spreadsheet",
        ),
        ("cbr.mp3", "audio/mpeg"),
        ("tagged.mp3", "audio/mpeg"),
        ("tone.wav", "audio/x-wav"),
        ("tone.flac", "audio/flac"),
        ("tone.ogg", "audio/ogg"),
        ("tone.m4a", "audio/x-m4a"),
        ("tone.aac", "audio/x-hx-aac-adts"),
        ("tone.wma", "video/x-ms-asf"),
        ("tune.mid", "audio/midi"),
        ("clip.mp4", "video/mp4"),
        ("clip.mov", "video/quicktime"),
        ("clip.avi", "video/x-msvideo"),
        ("clip.webm", "video/webm"),
        ("clip.mkv", "video/x-matroska"),
        ("clip.3gp", "video/3gpp"),
        ("clip.wmv", "video/x-ms-asf"),
        ("clip.flv", "video/x-flv"),
    ] {
        let found = finfo_candidates(&corpus(name)).unwrap_or_default();
        assert!(found.contains(&mime), "{name}: {found:?}");
    }
}

#[test]
fn an_ftyp_box_smaller_than_its_header_with_no_brand_is_data() {
    assert!(unnamed_box(b"\0\0\0\x04ftyp\0\0\0\0"));
    // A box of a header's size, a brand, or a file cut short, is not.
    assert!(!unnamed_box(b"\0\0\0\x08ftyp\0\0\0\0"));
    assert!(!unnamed_box(b"\0\0\0\x04ftypavif"));
    assert!(!unnamed_box(b"\0\0\0"));
}
