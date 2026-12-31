// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::encode;
use hyscribe_testkit::unhex;

use super::*;
use crate::header::getimagesize;
use crate::tests::{corpus, golden, hostile};

#[test]
fn matches_wp_read_image_metadata() {
    let mut read = 0;
    for (name, php) in golden("read") {
        let bytes = corpus(&name);
        // HyScribe reads no TIFF's size: WordPress never makes sizes of one.
        let Some(size) = getimagesize(&bytes) else {
            assert!(name.ends_with(".tif"), "{name}");
            continue;
        };
        let ours = wp_read_image_metadata(&bytes, &size, &SiteText::default())
            .map(|meta| encode(&Value::Array(meta)));
        assert_eq!(ours.as_deref(), Ok(php.as_slice()), "{name}");
        read += 1;
    }
    assert_eq!(read, 51);
}

/// A big endian TIFF block with one IFD of `entries`: tag, type, count and
/// value (at most four bytes inline, else after the IFD).
fn tiff(entries: &[(u16, u16, u32, &[u8])]) -> Vec<u8> {
    let mut head = b"MM\0*\0\0\0\x08".to_vec();
    head.extend((entries.len() as u16).to_be_bytes());
    let mut data: Vec<u8> = Vec::new();
    let data_at = 8 + 2 + 12 * entries.len() + 4;
    for &(tag, kind, count, value) in entries {
        head.extend(tag.to_be_bytes());
        head.extend(kind.to_be_bytes());
        head.extend(count.to_be_bytes());
        if value.len() <= 4 {
            let mut inline = value.to_vec();
            inline.resize(4, 0);
            head.extend(inline);
        } else {
            head.extend(((data_at + data.len()) as u32).to_be_bytes());
            data.extend(value);
        }
    }
    head.extend([0; 4]);
    head.extend(data);
    head
}

/// The small corpus JPEG with only `segment` as its EXIF.
fn with_exif(segment: &[u8]) -> Vec<u8> {
    let photo = corpus("small.jpg");
    let mut body = b"Exif\0\0".to_vec();
    body.extend(segment);
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1];
    out.extend(((body.len() + 2) as u16).to_be_bytes());
    out.extend(body);
    out.extend(&photo[2..]);
    out
}

fn read(bytes: &[u8]) -> Result<Vec<(Key, Value)>, Unported> {
    wp_read_image_metadata(bytes, &getimagesize(bytes).unwrap(), &SiteText::default())
}

fn field<'a>(meta: &'a [(Key, Value)], name: &str) -> &'a Value {
    &meta
        .iter()
        .find(|(k, _)| *k == Key::String(name.into()))
        .unwrap()
        .1
}

#[test]
fn leaves_what_would_stop_wordpress_otherwise_unported() {
    // Two values where WordPress hands one to trim(): its TypeError.
    let unported = [
        tiff(&[(0x0110, 3, 2, &[0, 1, 0, 2])]),
        tiff(&[(0x010E, 3, 2, &[0, 1, 0, 2])]),
        tiff(&[(0x013B, 3, 2, &[0, 1, 0, 2])]),
        tiff(&[(0x8298, 3, 2, &[0, 1, 0, 2])]),
        tiff(&[(0x9004, 3, 2, &[0, 1, 0, 2])]),
        // A date strtotime() is not ported for.
        tiff(&[(0x9004, 2, 9, b"tomorrow\0")]),
        tiff(&[(0x9004, 2, 20, b"2024:05:06 07:08:0a\0")]),
        tiff(&[(0x9004, 2, 20, b"2024:05:06 0715\0\0\0\0\0")]),
    ];
    for segment in unported {
        assert_eq!(read(&with_exif(&segment)), Err(Unported), "{segment:02x?}");
    }
    // No EXIF block, and a JPEG whose segments end before one.
    assert!(read(&corpus("small.jpg")).is_ok());
    assert_eq!(exif_segment(b"\xFF\xD8"), None);
    assert_eq!(exif_segment(b"\xFF\xD8\xFF\xE0\x00\x10ab"), None);
    assert_eq!(exif_segment(b"\xFF\xD8\x00"), None);
    assert_eq!(exif_segment(b"\xFF\xD8\x00\x00"), None);
    assert_eq!(exif_segment(b"\xFF\xD8\xFF\xE1"), None);
    assert_eq!(exif_segment(b"\xFF\xD8\xFF\xE1\x00"), None);
    assert_eq!(exif_segment(b"\xFF\xD8\xFF\xE1\x00\x06abcd\xFF\xDA"), None);
    // An IPTC time strtotime() is not ported for.
    let iptc = b"\xFF\xD8\xFF\xED\x00\x14\x1C\x02\x37\x00\x04abcd\x1C\x02\x3C\x00\x04efgh\xFF\xC0\x00\x11\x08\x00\x01\x00\x01\x01\0\0\0\0\0\0\0\0\0\xFF\xD9";
    assert_eq!(read(iptc), Err(Unported));
    // XMP with a prefix it does not bind, which libxml takes and the reader
    // does not, and one that ends before it starts.
    let mut xmp = corpus("small.jpg");
    xmp.extend(b"<x:xmpmeta><Iptc4xmpCore:AltTextAccessibility/></x:xmpmeta>");
    assert_eq!(read(&xmp), Err(Unported));
    let mut other = corpus("small.jpg");
    other.extend(b"</x:xmpmeta> AltTextAccessibility <x:xmpmeta>");
    assert_eq!(read(&other), Err(Unported));
}

/// The small JPEG with `iptc` datasets in an `APP13` and `segment` as its
/// EXIF.
fn with_both(iptc: &[(u8, &[u8])], segment: &[u8]) -> Vec<u8> {
    let mut iim = Vec::new();
    for &(dataset, value) in iptc {
        iim.extend([0x1C, 2, dataset]);
        iim.extend((value.len() as u16).to_be_bytes());
        iim.extend(value);
    }
    let jpeg = with_exif(segment);
    let mut app13 = vec![0xFF, 0xED];
    app13.extend(((iim.len() + 2) as u16).to_be_bytes());
    app13.extend(iim);
    [&jpeg[..2], &app13, &jpeg[2..]].concat()
}

fn text(value: &str) -> Value {
    Value::String(value.as_bytes().to_vec())
}

#[test]
fn takes_text_as_wp_read_image_metadata_does() {
    let ascii = |text: &str| [b"ASCII\0\0\0".as_slice(), text.as_bytes()].concat();
    let eighty = "e".repeat(80);
    let seventy_nine = "s".repeat(79);
    // A caption of 80 is too long for a title, of 79 not.
    for (caption, title) in [(&eighty, ""), (&seventy_nine, seventy_nine.as_str())] {
        let iptc = read(&with_both(&[(120, caption.as_bytes())], &tiff(&[]))).unwrap();
        assert_eq!(field(&iptc, "title"), &text(title));
        let description = read(&with_exif(&tiff(&[(
            0x010E,
            2,
            caption.len() as u32 + 1,
            format!("{caption}\0").as_bytes(),
        )])))
        .unwrap();
        assert_eq!(field(&description, "title"), &text(title));
        let comment = ascii(caption);
        let comment = read(&with_exif(&tiff(&[(
            0x9286,
            7,
            comment.len() as u32,
            &comment,
        )])))
        .unwrap();
        assert_eq!(field(&comment, "title"), &text(title));
    }
    // A date without a time is none; IPTC's credit and copyright win over
    // EXIF's.
    let artist = tiff(&[(0x013B, 2, 7, b"Artist\0"), (0x8298, 2, 5, b"Copy\0")]);
    let meta = read(&with_both(
        &[(55, b"20240506"), (110, b"Credit"), (116, b"Owner")],
        &artist,
    ))
    .unwrap();
    assert_eq!(field(&meta, "created_timestamp"), &text("0"));
    assert_eq!(
        (field(&meta, "credit"), field(&meta, "copyright")),
        (&text("Credit"), &text("Owner"))
    );
    // An IPTC caption is kept over an EXIF comment.
    let comment = ascii("Comment");
    let comment = tiff(&[(0x9286, 7, comment.len() as u32, &comment)]);
    let meta = read(&with_both(&[(120, b"Caption")], &comment)).unwrap();
    assert_eq!(field(&meta, "caption"), &text("Caption"));
    let meta = read(&with_both(&[(60, b"070809")], &tiff(&[]))).unwrap();
    assert_eq!(field(&meta, "created_timestamp"), &text("0"));
    // XMP without an alternative text reads as none.
    let mut xmp = corpus("small.jpg");
    xmp.extend(b"<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">a description</x:xmpmeta>");
    assert_eq!(field(&read(&xmp).unwrap(), "alt"), &text(""));
}

#[test]
fn reads_exif_as_wp_read_image_metadata_does() {
    // An orientation of 0, an ISO of 0 and no date read as not set; the
    // date's colons become dashes.
    let zeros = tiff(&[
        (0x0112, 3, 1, &[0, 0]),
        (0x8827, 3, 1, &[0, 0]),
        (0x9004, 2, 20, b"2024:05:06 07:08:09\0"),
    ]);
    let meta = read(&with_exif(&zeros)).unwrap();
    assert_eq!(field(&meta, "orientation"), &Value::String(b"0".to_vec()));
    assert_eq!(field(&meta, "iso"), &Value::String(b"0".to_vec()));
    assert_eq!(
        field(&meta, "created_timestamp"),
        &Value::String(b"1714979289".to_vec())
    );
    // A long comment alone is the caption, not the title.
    let long = [b"ASCII\0\0\0".as_slice(), &[b'c'; 90]].concat();
    let meta = read(&with_exif(&tiff(&[(0x9286, 7, long.len() as u32, &long)]))).unwrap();
    assert_eq!(field(&meta, "title"), &Value::String(Vec::new()));
    assert_eq!(field(&meta, "caption"), &Value::String(vec![b'c'; 90]));
    assert_eq!(exif_timestamp(b" 2024:05:06 07:08 "), Ok(Some(1714979280)));
    assert_eq!(exif_timestamp(b"2024"), Ok(None));
    // Text past a comment's NUL is not read.
    let comment = tiff(&[(0x9286, 7, 14, b"ASCII\0\0\0ab\0cd\0")]);
    assert_eq!(
        field(&read(&with_exif(&comment)).unwrap(), "caption"),
        &Value::String(b"ab".to_vec())
    );
    assert_eq!(utf8(b"Caf\xE9".to_vec()), "Caf\u{e9}".as_bytes());
    assert_eq!(timestamp(b"\xFF"), Err(Unported));
}

#[test]
fn reads_exif_only_within_its_segment() {
    // The description's offset points past the APP1, into the JPEG's own
    // bytes, which PHP reads as the value.
    let past = hostile("exif-past-app1.jpg");
    assert!(read(&past).is_ok());
    let app0 = [b"\xFF\xE0\x00\x10JFIF\0".as_slice(), &[0; 9]].concat();
    assert!(read(&[&past[..2], &app0, &past[2..]].concat()).is_ok());
}

#[test]
fn a_segment_shorter_than_its_length_field_holds_no_exif() {
    // The header reader sees `FF 02` past the first marker as its own
    // segment; this reader pairs `FF FF` and finds a length of 0 or 1.
    for length in [0u8, 1] {
        let mut file = b"\xFF\xD8\xFF\xFF\x00".to_vec();
        file.push(length);
        file.extend([2; 8]);
        assert_eq!(exif_segment(&file), None, "{length}");
        assert!(read(&with_exif(&file)).is_ok(), "{length}");
    }
    let mut jpeg = b"\xFF\xD8\xFF\xFF\x00\x00\x02".to_vec();
    jpeg.resize(197, 0);
    jpeg.extend(b"\xFF\xC0\x00\x11\x08\x00\x08\x00\x08\x01\x01\x11\x00");
    assert_eq!(
        getimagesize(&jpeg).map(|s| (s.width, s.height)),
        Some((8, 8))
    );
    assert_eq!(exif_segment(&jpeg), None);
    assert!(read(&jpeg).is_ok());
}

/// A TIFF block of three short entries, the last the orientation 6, its
/// directory 4 bytes past the header, in either byte order.
fn three_entries(little: bool) -> Vec<u8> {
    let short = |n: u16| {
        if little {
            n.to_le_bytes()
        } else {
            n.to_be_bytes()
        }
    };
    let long = |n: u32| {
        if little {
            n.to_le_bytes()
        } else {
            n.to_be_bytes()
        }
    };
    let mut out = if little { b"II" } else { b"MM" }.to_vec();
    out.extend(short(42));
    out.extend(long(12));
    out.extend([0xEE; 4]);
    out.extend(short(3));
    for (tag, value) in [(0x0100_u16, 640_u16), (0x0101, 480), (0x0112, 6)] {
        out.extend(short(tag));
        out.extend(short(3));
        out.extend(long(1));
        out.extend(short(value));
        out.extend([0, 0]);
    }
    out.extend(long(0));
    out
}

/// Several numbers are no orientation.
#[test]
fn an_array_of_orientations_gives_none() {
    let several = tiff(&[(0x0112, 3, 2, &[0, 6, 0, 1])]);
    assert_eq!(exif_orientation(&with_exif(&several)), None);
    let one = tiff(&[(0x0112, 3, 1, &[0, 6])]);
    assert_eq!(exif_orientation(&with_exif(&one)), Some(6));
}

/// The orientation alone is made upright, where the block has one whole.
#[test]
fn resets_the_orientation_alone() {
    for little in [false, true] {
        let block = three_entries(little);
        let mut photo = with_exif(&block);
        assert_eq!(exif_orientation(&photo), Some(6));
        let before = photo.clone();
        reset_orientation(&mut photo);
        assert_eq!(exif_orientation(&photo), Some(1), "{little}");
        let changed: Vec<usize> = (0..photo.len())
            .filter(|&n| photo[n] != before[n])
            .collect();
        assert_eq!(changed.len(), 1);
        // Cut before the number's end, it is not the block's to write.
        let value = block.len() - 8;
        for cut in [value, value + 1] {
            let mut photo = with_exif(&block[..cut]);
            let before = photo.clone();
            reset_orientation(&mut photo);
            assert_eq!(photo, before);
        }
        let mut whole = with_exif(&block[..value + 2]);
        let before = whole.clone();
        reset_orientation(&mut whole);
        assert_ne!(whole, before);
    }
    // The block after others, one of them XMP and one no metadata at all.
    let block = with_exif(&three_entries(false));
    let segment = |marker: u8, body: &[u8]| {
        let length = (body.len() + 2) as u16;
        [&[0xFF, marker][..], &length.to_be_bytes(), body].concat()
    };
    let (xmp, note) = (segment(0xE1, b"http://ns"), segment(0xE2, b"Exif\0\0none"));
    let mut photo = [&block[..2], &xmp, &note, &block[2..]].concat();
    assert_eq!(exif_orientation(&photo), Some(6));
    reset_orientation(&mut photo);
    assert_eq!(exif_orientation(&photo), Some(1));
    // A block cut short of its directory's place, and one with no
    // orientation.
    let mut other = three_entries(false);
    other[39] = 0x13;
    for block in [&b"MM\x00"[..], &other] {
        let mut photo = with_exif(block);
        let before = photo.clone();
        reset_orientation(&mut photo);
        assert_eq!(photo, before);
    }
    // No block, and one whose directory is past its end.
    let mut none = corpus("small.jpg");
    let before = none.clone();
    reset_orientation(&mut none);
    assert_eq!(none, before);
    let mut past = with_exif(b"MM\x00\x2a\xff\xff\xff\xff");
    let before = past.clone();
    reset_orientation(&mut past);
    assert_eq!(past, before);
}

/// The metadata blocks are the `APP1` and `APP13` segments before the
/// scan, whole; what is cut short or no segment ends them.
#[test]
fn keeps_the_metadata_blocks_alone() {
    let segment = |marker: u8, body: &[u8]| {
        let length = (body.len() + 2) as u16;
        [&[0xFF, marker][..], &length.to_be_bytes(), body].concat()
    };
    let (exif, iptc) = (segment(0xE1, b"Exif\0\0x"), segment(0xED, b"Photoshop"));
    let empty = segment(0xE2, b"");
    let kept = |parts: &[&[u8]]| metadata_segments(&[&[0xFF, 0xD8][..], &parts.concat()].concat());
    let both = [&exif[..], &iptc].concat();
    let quiet = segment(0xDB, b"tables");
    assert_eq!(kept(&[&exif, &empty, &quiet, &iptc]), both);
    assert_eq!(kept(&[&exif, &segment(0xDA, b"scan"), &iptc]), exif);
    assert_eq!(kept(&[&exif, &iptc[..iptc.len() - 1]]), exif);
    assert_eq!(kept(&[&exif, b"x", &iptc]), exif);
    for length in [0, 1] {
        assert_eq!(kept(&[&exif, &[0xFF, 0xE1, 0, length], &iptc]), exif);
    }
    assert_eq!(kept(&[&segment(0xE1, b"")]), segment(0xE1, b""));
    assert_eq!(kept(&[]), b"");
}

/// The meta of the small JPEG whose only EXIF is `entries`.
fn meta_of(entries: &[(u16, u16, u32, &[u8])]) -> Vec<(Key, Value)> {
    read(&with_exif(&tiff(entries))).unwrap()
}

#[test]
fn reads_the_windows_tags_and_unicode_comments_as_php_does() {
    // Big endian UCS-2 as ISO-8859-15: the euro is 0xA4, 0x4E2D has none.
    let xp = [0, b'C', 0, b'a', 0x20, 0xAC, 0x4E, 0x2D, 0, 0, 0, b'x'];
    let meta = meta_of(&[(0x9C9C, 1, 12, &xp), (0x9C9D, 1, 3, &[0, b'A', 0])]);
    assert_eq!(field(&meta, "caption"), &text("Ca\u{a4}?"));
    assert_eq!(field(&meta, "credit"), &text("A?"));
    // The artist is read before the author, the comment before the Windows one.
    let meta = meta_of(&[
        (0x9C9D, 1, 2, &[0, b'A']),
        (0x013B, 2, 4, b"Art\0"),
        (0x9286, 7, 10, b"ASCII\0\0\0ab"),
        (0x9C9C, 1, 2, &[0, b'x']),
    ]);
    assert_eq!(field(&meta, "credit"), &text("Art"));
    assert_eq!(field(&meta, "caption"), &text("ab"));
    let unicode = |bytes: &[u8]| {
        let comment = [b"UNICODE\0".as_slice(), bytes].concat();
        let meta = meta_of(&[(0x9286, 7, comment.len() as u32, &comment)]);
        field(&meta, "caption").clone()
    };
    assert_eq!(unicode(&[0, b'H', 0, b'i']), text("Hi"));
    assert_eq!(unicode(&[0xFF, 0xFE, b'H', 0, b'i', 0]), text("Hi"));
    assert_eq!(unicode(&[0xFE, 0xFF, 0, b'H', 0, b'i']), text("Hi"));
    assert_eq!(unicode(&[0xFF, 0xFE]), text(""));
    assert_eq!(unicode(&[0, b'H', 0]), text("H?"));
    assert_eq!(unicode(&[0xD8, 0, 0, b'A']), text("?A"));
    let jis = |bytes: &[u8]| {
        let comment = [b"JIS\0\0\0\0\0".as_slice(), bytes].concat();
        field(
            &meta_of(&[(0x9286, 7, comment.len() as u32, &comment)]),
            "caption",
        )
        .clone()
    };
    assert_eq!(jis(b"Hello"), text("Hello"));
    assert_eq!(jis(b""), text(""));
    // No code, an unknown one and a short one are the whole text to its NUL.
    let plain = |comment: &[u8]| {
        field(
            &meta_of(&[(0x9286, 7, comment.len() as u32, comment)]),
            "caption",
        )
        .clone()
    };
    assert_eq!(plain(b"\0\0\0\0\0\0\0\0Zero\0x"), text("Zero"));
    assert_eq!(plain(b"ascii\0\0\0low"), text("ascii"));
    assert_eq!(plain(b"abc"), text("abc"));
    assert_eq!(plain(b"ASCII"), text(""));
    assert_eq!(plain(b"ASCII\0\0\0"), text(""));
}

#[test]
fn keeps_the_fields_read_before_a_damaged_block() {
    type Entry<'a> = (u16, u16, u32, &'a [u8]);
    let named: Entry = (0x010E, 2, 3, b"Hi\0");
    let title = |meta: &[(Key, Value)]| field(meta, "title").clone();
    // A pointer beyond the block, a directory without room, an entry past
    // the file's end and a count PHP refuses.
    let beyond = [0, 0, 0xFF, 0xFF];
    let damaged: [Vec<Entry>; 4] = [
        vec![named, (0x8769, 4, 1, &beyond)],
        vec![named, (0x8825, 4, 1, &[0, 0, 0, 9])],
        vec![named, (0x0110, 2, 0x7FFF_FFFF, &[0, 0, 0xFF, 0xFF])],
        vec![named, (0x829D, 5, 0, &[])],
    ];
    for entries in damaged {
        assert_eq!(title(&meta_of(&entries)), text("Hi"), "{entries:?}");
    }
    // What follows the damage is not read.
    let after: [Entry; 2] = [(0x8769, 4, 1, &beyond), named];
    let meta = meta_of(&after);
    assert_eq!(title(&meta), text(""));
    // A block cut inside its directory holds none of it.
    let mut cut = tiff(&[named, (0x0110, 2, 3, b"X\0")]);
    cut.truncate(8 + 2 + 12);
    let cut = with_exif(&cut);
    assert!(read(&cut).is_ok());
    // A scan that fails after the block gives none of it.
    let full = with_exif(&tiff(&[named]));
    let size = getimagesize(&full).unwrap();
    let scan = full.windows(2).position(|w| w == [0xFF, 0xDA]).unwrap();
    let meta = wp_read_image_metadata(&full[..scan + 3], &size, &SiteText::default()).unwrap();
    assert_eq!(title(&meta), text(""));
    let meta = wp_read_image_metadata(&full, &size, &SiteText::default()).unwrap();
    assert_eq!(title(&meta), text("Hi"));
}

#[test]
fn reads_values_of_every_type_as_php_does() {
    let rational = [0, 0, 0, 5, 0, 0, 0, 2];
    let meta = meta_of(&[
        (0x829D, 5, 1, &rational),
        (0x920A, 3, 1, &[0, 50]),
        (
            0x829A,
            5,
            2,
            &[0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4],
        ),
        (0x8827, 3, 2, &[0, 200, 1, 144]),
        (0x0112, 3, 2, &[0, 6, 0, 1]),
    ]);
    assert_eq!(field(&meta, "aperture"), &text("2.5"));
    assert_eq!(field(&meta, "focal_length"), &text("50"));
    assert_eq!(field(&meta, "shutter_speed"), &text("Array"));
    assert_eq!(field(&meta, "iso"), &text("200"));
    assert_eq!(
        field(&meta, "orientation"),
        &Value::Array(vec![(Key::Int(0), text("6")), (Key::Int(1), text("1"))])
    );
    // A signed rational, a byte and a long take their own forms.
    let signed = [0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 2];
    let meta = meta_of(&[(0x920A, 10, 1, &signed), (0x829D, 1, 1, &[5])]);
    assert_eq!(field(&meta, "focal_length"), &text("-0.5"));
    assert_eq!(field(&meta, "aperture"), &text("0"));
    // A number or a text is read as its string, a fraction by its parts.
    let meta = meta_of(&[(0x829D, 2, 4, b"7/2\0"), (0x920A, 2, 4, b"9/0\0")]);
    assert_eq!(field(&meta, "aperture"), &text("3.5"));
    assert_eq!(field(&meta, "focal_length"), &text("0"));
}

#[test]
fn reads_the_exif_dates_as_strtotime_does() {
    // PHP 8.4's strtotime() of "$y-$m-$d $time" in UTC.
    for (text, php) in [
        ("2024:05:06 07:08:09", Some(1714979289)),
        ("2024:05:06 7:8", Some(1714979280)),
        ("2024:05:06", Some(1714953600)),
        ("2024:05:06 24:30:00", Some(1715041800)),
        ("2024:12:31 23:59:60", Some(1735689600)),
        ("0000:00:00 00:00:00", Some(-62169984000)),
        ("2024:00:00 00:00:00", Some(1701302400)),
        ("2024:02:30 00:00:00", Some(1709251200)),
        ("99:05:06 07:08:09", Some(925974489)),
        ("0:05:06", Some(957571200)),
        ("2024:13:01", None),
        ("2024:05:32", None),
        ("2024:05:06 25:00:00", None),
        ("2024:05:06 07:60:00", None),
        ("2024:05:06 07:08:61", None),
        ("2024:05:06 07", None),
        ("2024:05:06 07::09", None),
        ("2024:05:06 007:08:09", None),
        ("2024:05:06 07:08:09:10", None),
        ("2024:05:", None),
        ("2024::", None),
        ("::", None),
        ("::06", None),
        ("", None),
        ("   :  :     :  :  ", None),
        ("2024-05-06 07:08:09", None),
        ("2024/05/06", None),
        ("06.05.2024 07:08", None),
        ("2024-5-6 7:8:9", None),
    ] {
        assert_eq!(exif_timestamp(text.as_bytes()), Ok(php), "{text}");
    }
    for unported in [
        "2024-05-06T07:08:09",
        "2024-05/06",
        "2024-05-06-07",
        "20245-05-06",
        "2024-05-",
        ":05:06",
        "2024::06",
        "024:05:06",
        "20245:05:06",
        "2024:05:06 0715",
        "2024:05:06 07:08:09.5",
        "2024:05:06 am",
        "2024:05:06 07:08:09 +0200",
        "2024:005:06",
    ] {
        let got = exif_timestamp(unported.as_bytes());
        // A time after a second space is not read.
        assert!(
            got.is_err() || unported.ends_with("+0200"),
            "{unported}: {got:?}"
        );
    }
    // An IPTC time zone, as the offset it is.
    assert_eq!(timestamp(b"20240506 070809+0200"), Ok(Some(1714972089)));
}

#[test]
fn rounds_the_aperture_as_php_does() {
    for (n, php) in [
        (1.005, 1.01),
        (2.675, 2.68),
        (1.255, 1.26),
        (0.285, 0.29),
        (5.055, 5.06),
        (2.5, 2.5),
        (0.145, 0.15),
        (1.4, 1.4),
        (3.0, 3.0),
        (-2.675, -2.68),
        (1e16, 1e16),
    ] {
        assert_eq!(round2(n), php, "{n}");
    }
    assert!(round2(f64::NAN).is_nan());
}

/// The small JPEG with an APP1 of `tiff` and `tail`, whole segments, before
/// its scan, as `reference/uploads/exif-golden.php` makes it.
fn with_block(tiff: &[u8], tail: &[u8]) -> Vec<u8> {
    let photo = corpus("small.jpg");
    let scan = photo.windows(2).position(|w| w == [0xFF, 0xDA]).unwrap();
    let mut body = b"Exif\0\0".to_vec();
    body.extend(tiff);
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1];
    out.extend(((body.len() + 2) as u16).to_be_bytes());
    out.extend(body);
    out.extend(&photo[2..scan]);
    out.extend(tail);
    out.extend(&photo[scan..]);
    out
}

/// The cases of `exif.tsv` that PHP answers where this reader is
/// [`Unported`]: a date of a shape strtotime() is not ported for (a fraction
/// of a second, a time with no colon or a word, a year of three or five
/// digits, an empty year, a month of three digits, a T between the date
/// and the time) and text a check of the date's shape cannot read.
const UNPORTED: [&str; 15] = [
    "two-ascii-digitized",
    "date-33",
    "date-34",
    "date-35",
    "date-40",
    "date-47",
    "date-48",
    "date-49",
    "date-50",
    "date-59",
    "date-60",
    "date-63",
    "date-64",
    "date-65",
    "date-shape-10",
];

#[test]
fn matches_wp_read_image_metadata_over_exif_blocks() {
    let (mut cases, mut wrong) = (0, Vec::new());
    for line in include_str!("../../tests/golden/exif.tsv").lines() {
        let mut fields = line.split('\t').skip(1);
        let name = fields.next().unwrap();
        let tiff = unhex(fields.next().unwrap());
        let tail = unhex(fields.next().unwrap());
        let result = fields.next().unwrap();
        let file = with_block(&tiff, &tail);
        // No size, no metadata: PHP gives `false`.
        let ours = match getimagesize(&file) {
            Some(size) => wp_read_image_metadata(&file, &size, &SiteText::default())
                .map(|meta| encode(&Value::Array(meta))),
            None => Ok(b"b:0;".to_vec()),
        };
        let php = (result != "error").then(|| unhex(result));
        let matches = if UNPORTED.contains(&name) {
            ours == Err(Unported) && php.is_some()
        } else {
            ours.clone().ok() == php
        };
        if !matches {
            let show =
                |bytes: Option<&[u8]>| String::from_utf8_lossy(bytes.unwrap_or(b"-")).into_owned();
            let ours = ours.as_deref().ok();
            wrong.push(format!(
                "{name}\nours {}\nphp {}",
                show(ours),
                show(php.as_deref())
            ));
        }
        cases += 1;
    }
    assert_eq!(wrong, Vec::<String>::new());
    assert_eq!(cases, 353);
}

#[test]
fn reads_an_array_of_orientations_up_to_the_items_it_makes() {
    for (count, array) in [(16, true), (17, false)] {
        let values: Vec<u8> = (0..count)
            .flat_map(|n: u16| (n + 1).to_be_bytes())
            .collect();
        let block = tiff(&[(0x0112, 3, u32::from(count), &values)]);
        let meta = read(&with_exif(&block));
        if array {
            let meta = meta.unwrap();
            assert!(matches!(field(&meta, "orientation"), Value::Array(a) if a.len() == 16));
        } else {
            assert_eq!(meta, Err(Unported));
        }
    }
}
