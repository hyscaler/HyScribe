// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{decode as unserialize, md5};
use hyscribe_testkit::unhex;

use super::*;
use crate::codec::{Error, Limits, decode};
use crate::editor::Editor;
use crate::header::{ImageType, image_type};
use crate::hooks::NoHooks;
use crate::meta::SiteText;
use crate::subsizes::{Upload, wp_generate_attachment_metadata};
use crate::tests::{blank, similarity, sizes};

/// What ImageMagick reads of each file of the corpus and what WordPress
/// makes of it (`reference/uploads/bmp-golden.sh`).
const GOLDEN: &str = include_str!("../../tests/golden/bmp.tsv");

fn corpus(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/corpus-bmp/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|err| panic!("{path}: {err}"))
}

/// A file PHP made.
fn made_by_php(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/golden/bmp/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|err| panic!("{path}: {err}"))
}

/// The golden's lines of one kind, split into fields.
fn rows(kind: &str) -> Vec<Vec<&'static str>> {
    let lines = GOLDEN
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>());
    lines.filter(|fields| fields[0] == kind).collect()
}

fn pixels_of(bytes: &[u8]) -> Result<Pixels, Error> {
    decode(bytes, ImageType::Bmp, &Limits::default()).map(|decoded| decoded.pixels)
}

/// `pixels` as RGBA, as ImageMagick exports it.
fn rgba(pixels: &Pixels) -> Vec<u8> {
    let c = pixels.channels;
    let rgba = pixels.data.chunks(c).flat_map(|p| match c {
        1 => [p[0], p[0], p[0], 255],
        2 => [p[0], p[0], p[0], p[1]],
        3 => [p[0], p[1], p[2], 255],
        _ => [p[0], p[1], p[2], p[3]],
    });
    rgba.collect()
}

#[test]
fn reads_the_pixels_imagemagick_reads() {
    let mut read = 0;
    for fields in rows("pixels") {
        let [_, name, width, height, hash, alpha] = fields[..] else {
            panic!("{fields:?}");
        };
        let pixels = pixels_of(&corpus(name)).unwrap_or_else(|err| panic!("{name}: {err:?}"));
        assert_eq!(
            (pixels.width.to_string(), pixels.height.to_string()),
            (width.to_string(), height.to_string()),
            "{name}"
        );
        assert_eq!(pixels.has_alpha(), alpha == "1", "{name}");
        assert_eq!(md5(&rgba(&pixels)), hash, "{name}");
        read += 1;
    }
    assert_eq!(read, 20);
}

#[test]
fn makes_the_sizes_php_makes() {
    let outs = rows("out");
    let mut compared = 0;
    for fields in rows("meta") {
        let name = fields[1];
        let bytes = corpus(name);
        let upload = Upload {
            bytes: &bytes,
            file: &format!("2026/11/{name}"),
            attachment: 0,
        };
        let made = wp_generate_attachment_metadata(
            upload,
            "image/bmp",
            sizes(),
            &Limits::default(),
            &NoHooks,
            &SiteText::default(),
        )
        .unwrap();
        let php = unserialize(&unhex(fields[2])).unwrap();
        assert_eq!(blank(&made.meta), blank(&php), "{name}");
        let theirs: Vec<&str> = outs.iter().filter(|o| o[1] == name).map(|o| o[2]).collect();
        let ours: Vec<&str> = made.files.iter().map(|f| f.file.as_str()).collect();
        assert_eq!(ours, theirs, "{name}");
        for saved in &made.files {
            let file = made_by_php(&saved.file);
            let kind = image_type(&file).unwrap();
            assert_eq!(image_type(&saved.bytes), Some(kind), "{}", saved.file);
            let php = decode(&file, kind, &Limits::default()).unwrap().pixels;
            let ours = decode(&saved.bytes, kind, &Limits::default())
                .unwrap()
                .pixels;
            assert_eq!((ours.width, ours.height), (php.width, php.height));
            assert_eq!(ours.channels, php.channels, "{}", saved.file);
            let (psnr, ssim) = similarity(&ours, &php);
            assert!(
                psnr >= 25.0 && ssim >= 0.9,
                "{}: PSNR {psnr:.2} dB, SSIM {ssim:.4}",
                saved.file
            );
            if kind == ImageType::Bmp {
                // The headers are ImageMagick's, byte for byte, and so is the size.
                assert_eq!(saved.bytes.len(), file.len(), "{}", saved.file);
                assert_eq!(saved.bytes[..138], file[..138], "{}", saved.file);
            } else {
                let (ours, theirs) = (saved.bytes.len(), file.len());
                assert!(
                    ours * 2 >= theirs && ours <= theirs * 2,
                    "{}: {ours} {theirs}",
                    saved.file
                );
            }
            compared += 1;
        }
    }
    assert_eq!(compared, 20);
}

/// A file ImageMagick wrote, read and written again, is the same file.
#[test]
fn writes_what_imagemagick_writes() {
    for name in ["v5-24-150x150.bmp", "alpha32-150x150.bmp"] {
        let file = made_by_php(name);
        let pixels = pixels_of(&file).unwrap();
        assert_eq!(encode(&pixels).unwrap(), file, "{name}");
    }
    // Grey, grey with alpha, and rows that need padding.
    let grey = |channels: usize| Pixels {
        width: 3,
        height: 2,
        channels,
        data: (0..6 * channels as u8).collect(),
    };
    for (channels, bytes_a_pixel) in [(1usize, 3usize), (2, 4), (3, 3), (4, 4)] {
        let bytes = encode(&grey(channels)).unwrap();
        assert_eq!(bytes.len(), 138 + 2 * (3 * bytes_a_pixel).div_ceil(4) * 4);
        let back = pixels_of(&bytes).unwrap();
        assert_eq!((back.width, back.height), (3, 2));
        assert_eq!(rgba(&back), rgba(&grey(channels)), "{channels}");
    }
    // No pixels, or more than a file may hold.
    let empty = Pixels {
        width: 0,
        height: 0,
        channels: 3,
        data: Vec::new(),
    };
    assert_eq!(encode(&empty), None);
    let huge = Pixels {
        width: 1 << 16,
        height: 1 << 16,
        channels: 3,
        data: Vec::new(),
    };
    assert_eq!(encode(&huge), None);
    let nearly = Pixels {
        width: 4,
        height: 357_913_941,
        channels: 3,
        data: Vec::new(),
    };
    assert_eq!(encode(&nearly), None, "with the headers, past 32 bits");
    let overflowing = Pixels {
        width: u32::MAX,
        height: u32::MAX,
        channels: 3,
        data: Vec::new(),
    };
    assert_eq!(encode(&overflowing), None, "the row bytes overflow usize");
}

#[test]
fn a_header_longer_than_version_3_is_bmp() {
    for (name, mime) in [
        ("v3-24.bmp", "image/jpeg"),
        ("os2.bmp", "image/jpeg"),
        ("rgb32.bmp", "image/jpeg"),
        ("rle4.bmp", "image/jpeg"),
        ("v5-24.bmp", "image/bmp"),
        ("alpha32.bmp", "image/bmp"),
    ] {
        assert_eq!(output_mime(&corpus(name)), mime, "{name}");
    }
    assert_eq!(output_mime(b"BM"), "image/jpeg");
}

#[test]
fn the_editor_makes_sizes_of_a_bmp_only() {
    let limits = Limits::default();
    let v3 = corpus("v3-24.bmp");
    let v5 = corpus("v5-24.bmp");
    assert!(matches!(
        Editor::load(&v3, "", &limits, &NoHooks),
        Err(Error::Undecodable)
    ));
    let editor = Editor::load_for_sizes(&v3, "2026/11/V3.BMP", &limits, &NoHooks).unwrap();
    assert_eq!(editor.mime(), "image/jpeg");
    assert_eq!(editor.generate_filename(None), "2026/11/V3-180x170.jpg");
    let editor = Editor::load_for_sizes(&v5, "2026/11/V5.BMP", &limits, &NoHooks).unwrap();
    assert_eq!(editor.mime(), "image/bmp");
    assert_eq!(editor.generate_filename(None), "2026/11/V5-180x170.bmp");
    // A JPEG made of a BMP takes the extension whether or not it has a folder.
    let editor = Editor::load_for_sizes(&v3, "V3.BMP", &limits, &NoHooks).unwrap();
    assert_eq!(editor.generate_filename(None), "V3-180x170.jpg");
}

/// A file too short to name its pixels' offset or its header's size is none,
/// as is a palette longer than its bits hold.
#[test]
fn a_bmp_too_short_or_with_too_large_a_palette_is_none() {
    assert!(read(b"BM").is_none());
    assert!(read(&[b"BM".as_slice(), &[0; 11]].concat()).is_none());
    assert!(read(&[b"BM".as_slice(), &[0; 12]].concat()).is_none());
    assert!(palette(&[0; 64], 0, (1, 3), false).is_none());
    assert_eq!(palette(&[0; 64], 0, (1, 2), false).unwrap().len(), 2);
    // An entry of OS/2's header has no fourth byte.
    let entries = [1, 2, 3, 4, 5, 6, 7, 8];
    let of = |os2| palette(&entries, 0, (1, 0), os2).unwrap();
    assert_eq!(of(true), [[3, 2, 1], [6, 5, 4]]);
    assert_eq!(of(false), [[3, 2, 1], [7, 6, 5]]);
}

/// `bytes` with `patches` written at their places.
fn patched(bytes: &[u8], patches: &[(usize, &[u8])]) -> Vec<u8> {
    let mut bytes = bytes.to_vec();
    for (at, patch) in patches {
        bytes[*at..*at + patch.len()].copy_from_slice(patch);
    }
    bytes
}

/// What a file that is not whole, or that names what is not read, is.
#[test]
fn refuses_what_it_does_not_read() {
    let v3 = corpus("v3-24.bmp");
    let pal8 = corpus("pal8.bmp");
    let rle8 = corpus("rle8.bmp");
    let rgb565 = corpus("rgb565.bmp");
    let word = |n: u32| n.to_le_bytes();
    for (what, bytes) in [
        ("no file", Vec::new()),
        ("not a BMP", b"XM".repeat(40)),
        ("no headers", v3[..13].to_vec()),
        ("a header of 64", patched(&v3, &[(14, &word(64))])),
        ("a header of 20", patched(&v3, &[(14, &word(20))])),
        ("two planes", patched(&v3, &[(26, &[2, 0])])),
        ("no width", patched(&v3, &[(18, &word(0))])),
        ("a negative width", patched(&v3, &[(18, &word(u32::MAX))])),
        ("no height", patched(&v3, &[(22, &word(0))])),
        ("3 bits a pixel", patched(&v3, &[(28, &[3, 0])])),
        ("24 bits, run length", patched(&v3, &[(30, &word(1))])),
        ("16 bits, run length", patched(&rgb565, &[(30, &word(2))])),
        (
            "a top down run length file",
            patched(&rle8, &[(22, &word((-170i32) as u32))]),
        ),
        (
            "pixels past the file",
            patched(&v3, &[(10, &word(v3.len() as u32 + 1))]),
        ),
        ("a short file", v3[..v3.len() - 1].to_vec()),
        ("300 colours", patched(&pal8, &[(46, &word(300))])),
        (
            "a palette past the file",
            patched(&pal8, &[(10, &word(54))])[..100].to_vec(),
        ),
        (
            "masks past the file",
            patched(&rgb565, &[(10, &word(54))])[..60].to_vec(),
        ),
        (
            "a mask in two runs",
            patched(&rgb565, &[(54, &word(0x00ff_00ff))]),
        ),
    ] {
        assert!(read(&bytes).is_none(), "{what}");
        let kind = ImageType::Bmp;
        let decoded = decode(&bytes, kind, &Limits::default());
        assert!(decoded.is_err(), "{what}");
    }
    for n in 0..4 {
        let mut broken = [0xff_0000, 0xff00, 0xff, 0xff00_0000];
        broken[n] = 0b101;
        let extra = masks(&broken);
        let bmp = file(56, (1, 1), (32, BITFIELDS), (&extra, &[0; 4]));
        assert!(read(&bmp).is_none(), "mask {n}");
    }
    // Every header field is required in both header layouts.
    let os2 = corpus("os2.bmp");
    for (name, bytes, ends) in [
        ("version 3", v3.clone(), vec![18, 22, 26, 28, 30, 46]),
        ("OS/2", os2, vec![18, 20, 22, 24]),
    ] {
        for end in ends {
            assert!(read(&bytes[..end]).is_none(), "{name}, {end} bytes");
        }
    }
    // No colours counted means all of them, and a run length file with no data
    // is a picture of its first colour.
    let all = patched(&pal8, &[(46, &word(0))]);
    assert_eq!(pixels_of(&all), pixels_of(&pal8));
    let offset = u32::from_le_bytes(rle8[10..14].try_into().unwrap()) as usize;
    let bare = pixels_of(&rle8[..offset]).unwrap();
    assert!(
        bare.data
            .chunks(bare.channels)
            .all(|p| p == &bare.data[..bare.channels])
    );
    // An index past a palette of 4, and what the pixels are given beyond the file.
    let few = patched(&pal8, &[(46, &word(4))]);
    assert_eq!(pixels_of(&few), Err(Error::Undecodable));
    let info = read(&v3).unwrap();
    assert!(info.pixels(&v3[..10]).is_none(), "no data");
    assert!(info.pixels(&v3[..100]).is_none(), "too few rows");
}

#[test]
fn holds_the_size_to_the_limits_before_it_reads_the_pixels() {
    let v3 = corpus("v3-24.bmp");
    let small = Limits {
        area: 100,
        ..Limits::default()
    };
    assert!(matches!(
        decode(&v3, ImageType::Bmp, &small),
        Err(Error::TooLarge(_))
    ));
    // A header that names a picture of 2 billion pixels in a few bytes.
    let big = patched(
        &v3,
        &[
            (18, &[0xff, 0xff, 0xff, 0x3f]),
            (22, &[0xff, 0xff, 0xff, 0x3f]),
        ],
    );
    assert!(read(&big).is_none());
    assert!(matches!(
        decode(&big, ImageType::Bmp, &Limits::default()),
        Err(Error::TooLarge(_) | Error::Undecodable)
    ));
}

/// A 40 byte header file of `bits` a pixel, `width` by `height`, `compression`,
/// with `extra` (masks or a palette) after the header and then `pixels`.
fn file(
    dib: u32,
    (width, height): (i32, i32),
    (bits, compression): (u16, u32),
    body: (&[u8], &[u8]),
) -> Vec<u8> {
    let (extra, pixels) = body;
    // The masks of a long header are in it; after a short one they come before the pixels.
    let offset = if dib == 40 {
        54 + extra.len()
    } else {
        14 + dib as usize
    };
    let mut out = vec![0u8; offset];
    out[..2].copy_from_slice(b"BM");
    out[10..14].copy_from_slice(&(offset as u32).to_le_bytes());
    out[14..18].copy_from_slice(&dib.to_le_bytes());
    out[18..22].copy_from_slice(&width.to_le_bytes());
    out[22..26].copy_from_slice(&height.to_le_bytes());
    out[26..28].copy_from_slice(&1u16.to_le_bytes());
    out[28..30].copy_from_slice(&bits.to_le_bytes());
    out[30..34].copy_from_slice(&compression.to_le_bytes());
    out[54..54 + extra.len()].copy_from_slice(extra);
    out.extend(pixels);
    out
}

fn masks(list: &[u32]) -> Vec<u8> {
    list.iter().flat_map(|m| m.to_le_bytes()).collect()
}

#[test]
fn reads_pixels_by_their_masks() {
    // 5 6 5 bits, as the file says.
    let m = masks(&[0xf800, 0x07e0, 0x001f]);
    let px = [0xffu8, 0xff, 0x00, 0xf8, 0xe0, 0x07, 0x1f, 0x00];
    let bmp = file(40, (4, 1), (16, BITFIELDS), (&m, &px));
    let got = pixels_of(&bmp).unwrap();
    assert_eq!(got.channels, 3);
    assert_eq!(got.data, [255, 255, 255, 255, 0, 0, 0, 255, 0, 0, 0, 255]);
    // 4 4 4 4 bits with alpha, in a 56 byte header.
    let m = masks(&[0x0f00, 0x00f0, 0x000f, 0xf000]);
    let bmp = file(56, (1, 1), (16, BITFIELDS), (&m, &[0x05, 0x8f, 0, 0]));
    let got = pixels_of(&bmp).unwrap();
    assert_eq!((got.channels, got.data), (4, vec![255, 0, 0x55, 0x88]));
    // A 32 bit file with three masks has no alpha, whatever its fourth byte is.
    let m = masks(&[0xff_0000, 0xff00, 0xff]);
    let bmp = file(40, (1, 1), (32, BITFIELDS), (&m, &[1, 2, 3, 200]));
    assert_eq!(pixels_of(&bmp).unwrap().data, [3, 2, 1]);
    // With four, in a 40 byte header's alpha masks, it has.
    let m = masks(&[0xff_0000, 0xff00, 0xff, 0xff00_0000]);
    let bmp = file(40, (1, 1), (32, ALPHA_BITFIELDS), (&m, &[1, 2, 3, 200]));
    assert_eq!(pixels_of(&bmp).unwrap().data, [3, 2, 1, 200]);
    // Ten bits a colour and two of alpha, in a version 4 header, and a mask missing.
    let m = masks(&[0x3ff0_0000, 0x000f_fc00, 0x0000_03ff, 0xc000_0000]);
    let v = 0x4000_0000u32 | 0x3ff << 20 | 0x200 << 10 | 0x001;
    let bmp = file(108, (1, 1), (32, BITFIELDS), (&m, &v.to_le_bytes()));
    assert_eq!(pixels_of(&bmp).unwrap().data, [255, 128, 0, 0x55]);
    let m = masks(&[0xff_0000, 0, 0]);
    let bmp = file(52, (1, 1), (32, BITFIELDS), (&m, &[1, 2, 3, 0]));
    assert_eq!(pixels_of(&bmp).unwrap().data, [3, 0, 0]);
    // 16 bits with no masks are 5 5 5; 32 with none read as bytes.
    let bmp = file(40, (1, 1), (16, RGB), (&[], &[0xff, 0x7f, 0, 0]));
    assert_eq!(rgba(&pixels_of(&bmp).unwrap()), [255; 4]);
    let bmp = file(40, (1, 1), (32, RGB), (&[], &[1, 2, 3, 0]));
    assert_eq!(pixels_of(&bmp).unwrap().data, [3, 2, 1]);
    let bmp = file(40, (1, 1), (32, RGB), (&[], &[1, 2, 3, 4]));
    assert_eq!(pixels_of(&bmp).unwrap().data, [3, 2, 1, 4]);
}

/// What `eight()` makes of a field: its value scaled to 255, rounded.
#[test]
fn scales_a_field_to_eight_bits() {
    for width in (1..=16u32).filter(|w| !(5..=6).contains(w)) {
        let largest = (1u64 << width) - 1;
        for value in [0, 1, largest / 3, largest / 2, largest - 1, largest] {
            let want = (value as f64 * 255.0 / largest as f64 + 0.5).floor() as u8;
            assert_eq!(eight(value as u32, (0, width)), want, "{value} in {width}");
        }
    }
    assert_eq!(eight(3 << 5, (5, 5)), 25);
    assert_eq!(eight(9 << 3, (3, 6)), 37);
    assert_eq!(eight(0xdead_beef, (0, 32)), 0xde);
    assert_eq!(eight(7, (0, 0)), 0);
    assert_eq!(field(0).map(|(_, width)| width), Some(0));
    assert_eq!(field(0xff), Some((0, 8)));
    assert_eq!(field(0xf0), Some((4, 4)));
    assert_eq!(field(u32::MAX), Some((0, 32)));
    assert_eq!(field(1 << 31), Some((31, 1)));
    assert_eq!(field(0b101), None);
    assert_eq!(mask_of(0), 0);
    assert_eq!(mask_of(32), u32::MAX);
}

/// Run length bitmaps: encoded runs, absolute runs, deltas, ends of lines and
/// of the bitmap, and what runs past an edge.
#[test]
fn reads_run_lengths() {
    // Four colours, as blue green red and a spare byte.
    let palette = [0, 0, 0, 0, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 0];
    let rle = |bits, width, height, data: &[u8]| {
        let compression = if bits == 8 { RLE8 } else { RLE4 };
        let mut bmp = file(40, (width, height), (bits, compression), (&palette, data));
        // Four colours used.
        bmp[46..50].copy_from_slice(&4u32.to_le_bytes());
        bmp
    };
    let indexes = |bmp: &[u8]| {
        let info = read(bmp).unwrap();
        info.run_lengths(&bmp[info.offset..])
    };
    // Rows from the bottom: a run of four ones; three literals and a run;
    // a skip of one, two threes, and a run of five twos past the edge.
    let data = [
        4, 1, 0, 0, //
        0, 3, 2, 3, 2, 0, 1, 1, 0, 0, //
        0, 2, 1, 0, 2, 3, 5, 2, 0, 1,
    ];
    let bmp = rle(8, 4, 3, &data);
    assert_eq!(indexes(&bmp), [0, 3, 3, 2, 2, 3, 2, 1, 1, 1, 1, 1]);
    let bad_colour = rle(8, 1, 1, &[1, 4]);
    assert_eq!(pixels_of(&bad_colour), Err(Error::Undecodable));
    let pixels = pixels_of(&bmp).unwrap();
    assert_eq!(pixels.data[..3], [0, 0, 0], "index 0 is the first colour");
    assert_eq!(pixels.data[3..6], [0, 0, 255]);
    // Nibbles: a run of three alternating and an absolute run of three, whose
    // third is past the edge; then an absolute run of five, padded, and a run.
    let bmp = rle(4, 5, 1, &[3, 0x12, 0, 3, 0x34, 0x50, 0, 1]);
    assert_eq!(indexes(&bmp), [1, 2, 1, 3, 4]);
    let data = [0, 5, 0x12, 0x34, 0x50, 0, 2, 0x31, 0, 1];
    assert_eq!(indexes(&rle(4, 8, 1, &data)), [1, 2, 3, 4, 5, 3, 1, 0]);
    // Past the top, a delta below the bitmap and a run on it are lost, from
    // the row just under it too.
    for down in [1, 3] {
        let bmp = rle(8, 2, 1, &[0, 2, 0, down, 1, 1, 0, 1]);
        assert_eq!(indexes(&bmp), [0, 0]);
    }
    // A run past the right edge does not wrap into the next row, and the end
    // of the bitmap ends the data.
    let bmp = rle(8, 2, 2, &[3, 1, 0, 1, 1, 2]);
    assert_eq!(indexes(&bmp), [0, 0, 1, 1]);
    let bmp = rle(8, 2, 2, &[2, 1, 0, 0, 3, 2]);
    assert_eq!(indexes(&bmp), [2, 2, 1, 1]);
    let bmp = rle(8, 4, 1, &[1, 1, 0, 1, 2, 2]);
    assert_eq!(indexes(&bmp), [1, 0, 0, 0]);
    // Padding: a run of an even number of bytes has none, of an odd one has one.
    let data = [0, 4, 1, 2, 3, 3, 0, 5, 1, 1, 1, 1, 1, 0, 3, 2];
    let bmp = rle(8, 12, 1, &data);
    assert_eq!(indexes(&bmp), [1, 2, 3, 3, 1, 1, 1, 1, 1, 2, 2, 2]);
    let data = [0, 4, 0x12, 0x34, 3, 0x55, 0, 4, 0x67, 0x89, 1, 0xaa];
    let bmp = rle(4, 9, 1, &data);
    assert_eq!(indexes(&bmp), [1, 2, 3, 4, 5, 5, 5, 6, 7]);
    // Ends early: in a pair, in a delta and in an absolute run.
    let bmp = rle(8, 2, 1, &[1, 1, 1]);
    assert_eq!(indexes(&bmp), [1, 0]);
    let bmp = rle(8, 2, 1, &[1, 1, 0, 2, 1]);
    assert_eq!(indexes(&bmp), [1, 0]);
    let bmp = rle(8, 2, 1, &[0, 3, 1]);
    assert_eq!(indexes(&bmp), [1, 0]);
    // No end marker.
    let bmp = rle(8, 2, 2, &[2, 2, 0, 0, 2, 3]);
    assert_eq!(indexes(&bmp), [3, 3, 2, 2]);
}
