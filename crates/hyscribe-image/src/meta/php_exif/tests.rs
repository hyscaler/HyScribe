// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

/// One 12 byte directory entry of a big endian block.
fn entry(tag: u16, format: u16, count: u32, value: [u8; 4]) -> Vec<u8> {
    [
        tag.to_be_bytes().as_slice(),
        &format.to_be_bytes(),
        &count.to_be_bytes(),
        &value,
    ]
    .concat()
}

/// A directory of `entries` and no next one.
fn directory(entries: &[Vec<u8>]) -> Vec<u8> {
    let mut out = (entries.len() as u16).to_be_bytes().to_vec();
    out.extend(entries.concat());
    out.extend([0; 4]);
    out
}

/// A JPEG whose first segment is an APP1 of `tiff` with `tail` after it.
fn jpeg(tiff: &[u8], tail: &[u8]) -> Vec<u8> {
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1];
    out.extend(((tiff.len() + 8) as u16).to_be_bytes());
    out.extend(b"Exif\0\0");
    out.extend(tiff);
    out.extend(tail);
    out
}

fn block(directories: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"MM\0*\0\0\0\x08".to_vec();
    out.extend(directories.concat());
    out
}

#[test]
fn a_last_segment_ends_the_scan_where_the_file_does() {
    let artist = entry(0x013B, 2, 2, *b"A\0\0\0");
    let tiff = block(&[directory(&[artist])]);
    for marker in [0xD9, 0xDA] {
        let file = jpeg(&tiff, &[0xFF, marker, 0, 2]);
        let exif = read(&file);
        assert_eq!(exif.get(0x013B), Some(&Pv::Str(b"A".to_vec())), "{marker}");
        // One byte short of its length, the scan fails and holds nothing.
        let file = jpeg(&tiff, &[0xFF, marker, 0, 3]);
        assert!(read(&file).get(0x013B).is_none(), "{marker}");
    }
}

/// A file that is no JPEG, or ends inside its markers or before a
/// directory of its block fits, holds no value.
#[test]
fn a_file_cut_short_holds_nothing() {
    let artist = entry(0x013B, 2, 2, *b"A\0\0\0");
    let whole = jpeg(&block(&[directory(&[artist])]), &[0xFF, 0xD9, 0, 2]);
    assert_eq!(read(&whole).get(0x013B), Some(&Pv::Str(b"A".to_vec())));
    let cut = [
        &b""[..],
        b"\xFF",
        b"GIF89a",
        b"\xFF\xD8",
        b"\xFF\xD8\xFF",
        b"\xFF\xD8\xFF\xE1",
        b"\xFF\xD8\xFF\xE1\x00",
    ];
    for file in cut {
        assert!(read(file).get(0x013B).is_none(), "{file:02x?}");
    }
    // The directory starts where its segment, and the file, end: or one
    // byte before.
    for tiff in [&b"MM\0*\0\0\0\x08"[..], b"MM\0*\0\0\0\x08\0"] {
        let file = jpeg(tiff, &[]);
        assert!(read(&file).get(0x013B).is_none(), "{tiff:02x?}");
    }
}

#[test]
fn directories_that_lead_to_each_other_are_read_within_a_budget() {
    // Five directories, the first four of a thousand pointers each to the
    // next: more entries than anyone reads. The first path reaches the last.
    let counts = [1001usize, 1000, 1000, 1000, 1];
    let mut at = 8usize;
    let mut starts = Vec::new();
    for count in counts {
        starts.push(at as u32);
        at += 2 + 12 * count + 4;
    }
    let mut directories = Vec::new();
    for level in 0..5 {
        let mut entries = if level == 4 {
            vec![entry(0x013B, 2, 2, *b"E\0\0\0")]
        } else {
            vec![entry(0x8769, 4, 1, starts[level + 1].to_be_bytes()); 1000]
        };
        if level == 0 {
            entries.push(entry(0x0110, 2, 2, *b"Z\0\0\0"));
        }
        directories.push(directory(&entries));
    }
    let tiff = block(&directories);
    assert!(tiff.len() < 65_000, "{}", tiff.len());
    let file = jpeg(&tiff, &[0xFF, 0xD9, 0, 2]);
    let exif = read(&file);
    assert_eq!(exif.get(0x013B), Some(&Pv::Str(b"E".to_vec())));
    // The budget ran out before the first directory's last entry.
    assert!(exif.get(0x0110).is_none());
}

#[test]
fn only_the_last_value_of_a_tag_is_kept_in_each_place() {
    let repeated = || {
        let mut entries = Vec::new();
        for _ in 0..500 {
            entries.push(entry(0x0110, 2, 2, *b"M\0\0\0"));
            entries.push(entry(0x9286, 7, 4, *b"abcd"));
        }
        entries
    };
    let mut main = repeated();
    let main_size = 2 + 12 * (main.len() + 1) + 4;
    main.push(entry(0x8769, 4, 1, (8 + main_size as u32).to_be_bytes()));
    let mut exif = repeated();
    exif.push(entry(0x0110, 2, 2, *b"X\0\0\0"));
    let file = jpeg(
        &block(&[directory(&main), directory(&exif)]),
        &[0xFF, 0xD9, 0, 2],
    );
    let read = read(&file);
    // The main directory's model, the EXIF directory's, one comment.
    assert_eq!(read.events.len(), 3);
    let main_model = |e: &&Event<'_>| e.section == Section::Ifd0 && e.tag == 0x0110;
    assert_eq!(read.events.iter().filter(main_model).count(), 1);
    assert_eq!(read.events.iter().filter(|e| e.tag == 0x9286).count(), 1);
    assert_eq!(read.work().0, 0);
    assert_eq!(read.get(0x0110), Some(&Pv::Str(b"X".to_vec())));
}

/// A file of `size` bytes whose main directory holds an entry for each tag
/// of `tags`, each naming `size / width` items at the same offset.
fn spanning(tags: &[(u16, u16, usize)], size: usize, copies: usize) -> Vec<u8> {
    let entries_len = 2 + 12 * tags.len() * copies + 4;
    let data = 8 + entries_len;
    let mut entries = Vec::new();
    for _ in 0..copies {
        for &(tag, format, width) in tags {
            let count = ((size - data) / width) as u32;
            entries.push(entry(tag, format, count, (data as u32).to_be_bytes()));
        }
    }
    let mut tiff = block(&[directory(&entries)]);
    tiff.resize(size, b'a');
    jpeg(&tiff, &[0xFF, 0xD9, 0, 2])
}

#[test]
fn entries_naming_the_whole_file_cost_nothing_until_asked_for() {
    let tags = [
        (0x010E, 2, 1),
        (0x9286, 7, 1),
        (0x9C9C, 1, 1),
        (0x8827, 3, 2),
        (0x829A, 5, 8),
        (0x0112, 10, 8),
    ];
    let file = spanning(&tags, 40_000, 20);
    let read = read(&file);
    assert_eq!(read.events.len(), tags.len());
    assert_eq!(read.work().0, 0);
    for (tag, ..) in tags {
        read.get(tag);
        read.get(tag);
    }
    let (work, len) = read.work();
    assert!(work <= WORK_FACTOR * len, "{work} of {len}");
    // Arrays were made as far as a reader looks, not for every item.
    assert!(read.count(0x8827) > ITEMS as u32);
    assert!(matches!(read.get(0x8827), Some(Pv::Arr(items)) if items.len() == ITEMS));
}

#[test]
fn every_wanted_tag_spanning_the_file_stays_within_the_budget() {
    let tags: Vec<(u16, u16, usize)> = WANTED.iter().map(|&t| (t, 2, 1)).collect();
    let file = spanning(&tags, 60_000, 1);
    let read = read(&file);
    for tag in WANTED {
        read.get(tag);
        read.get(tag);
    }
    let (work, len) = read.work();
    assert!(work > len, "{work}");
    assert!(work <= WORK_FACTOR * len, "{work} of {len}");
}

#[test]
fn an_array_costs_its_first_items_only() {
    let file = spanning(&[(0x8827, 3, 2)], 4_000, 1);
    let read = read(&file);
    read.get(0x8827);
    assert_eq!(read.work().0, ITEMS * 2);
    let file = spanning(&[(0x829A, 5, 8)], 4_000, 1);
    let read = self::read(&file);
    read.get(0x829A);
    assert_eq!(read.work().0, ITEMS * 8);
}
