// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{Float, encode, lookup};
use hyscribe_testkit::unhex;

use super::*;
use crate::tests::corpus;
use crate::upload::wp_check_filetype;

const GOLDEN: &str = include_str!("../../tests/golden/getid3.tsv");

/// A sample of `reference/getid3/mp3-samples.py`, `mp4-samples.py` or
/// `media-samples.py`, in the folder `kind`.
pub(super) fn sample(kind: &str, name: &str) -> Vec<u8> {
    let path = format!("{}/tests/{kind}/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(path).unwrap()
}

/// Every golden file: its name, bytes and PHP's serialized metadata.
fn files() -> Vec<(String, Vec<u8>, Vec<u8>)> {
    GOLDEN
        .lines()
        .map(|line| {
            let f: Vec<&str> = line.split('\t').collect();
            match f[0] {
                "corpus" => (f[1].to_string(), corpus(f[1]), unhex(f[2])),
                "mp3" | "mp4" | "media" => (f[1].to_string(), sample(f[0], f[1]), unhex(f[2])),
                _ => (f[1].to_string(), unhex(f[2]), unhex(f[3])),
            }
        })
        .collect()
}

/// What `wp_generate_attachment_metadata()` reads a file with, by its name.
fn read(name: &str, bytes: &[u8]) -> Result<Vec<Entry>, Unported> {
    let video = wp_check_filetype(name, false).is_some_and(|(_, kind)| kind.starts_with("video/"));
    if video {
        wp_read_video_metadata(bytes)
    } else {
        wp_read_audio_metadata(bytes, b"")
    }
}

/// Whatever it reads, it reads as getID3 does; the rest is left.
#[test]
fn matches_getid3() {
    let (mut read_files, mut left, mut wrong) = (Vec::new(), Vec::new(), Vec::new());
    for (name, bytes, php) in files() {
        match read(&name, &bytes) {
            Ok(meta) => {
                let ours = encode(&Value::Array(meta));
                if ours != php {
                    wrong.push(format!(
                        "{name}: {} PHP {}",
                        String::from_utf8_lossy(&ours),
                        String::from_utf8_lossy(&php)
                    ));
                }
                read_files.push(name);
            }
            Err(Unported) => left.push(name),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(read_files.len(), READ);
    let known = [
        ".mp4", ".m4a", ".m4v", ".mov", ".3gp", ".3g2", ".flac", ".ogg", ".webm", ".mkv", ".mka",
        ".wav",
    ];
    let left_known: Vec<&str> = left
        .iter()
        .map(String::as_str)
        .filter(|name| known.iter().any(|ext| name.ends_with(ext)))
        .collect();
    assert_eq!(left_known, LEFT);
}

/// The files of the formats read here that are left, each for a reason of the ADR 0020
/// amendment.
const LEFT: [&str; 64] = [
    "cmov-bomb.mov",
    "codec-short-entry.mp4",
    "codec-short-zero-vendor.mp4",
    "count-free-top.mp4",
    "count-free.mp4",
    "cover-bmp.m4a",
    "cover-box-small.m4a",
    "cover-unknown-zero.m4a",
    "cover-unknown.m4a",
    "cover-unknown.mp4",
    "esds-gps-inside.m4a",
    "iphone-android-picture-key.mov",
    "iphone-chapters-key.mov",
    "iphone-picture-key.mov",
    "keys-overclaim.mov",
    "keys-past.mov",
    "keys-short.mov",
    "mdat-chapter-newline.mp4",
    "mdat-chapters.mp4",
    "mdat-mpeg-after.mp4",
    "mdat-nested.mp4",
    "mdat-wide-chapters.mp4",
    "mdhd-short.mp4",
    "mdhd-zero-scale.mp4",
    "mov-audio-vendor.mov",
    "mvhd-short.mp4",
    "mvhd-v1.mp4",
    "mvhd-zero-scale.mp4",
    "nest-40.mp4",
    "nest-70.mp4",
    "numbered-empty.mov",
    "numbered-four-zeros.mov",
    "other-dref-overclaim.mp4",
    "other-dss.mp4",
    "other-elst-overclaim.mp4",
    "other-frea.mov",
    "other-gps.mp4",
    "other-heic.mp4",
    "other-id32.mp4",
    "other-iods-overclaim.mp4",
    "other-mk.mp4",
    "other-tagged.mp4",
    "other-thumbnail.mov",
    "other-tref.mov",
    "other-uuid-360fly.mp4",
    "size-64-small.mp4",
    "size-small-top.mp4",
    "size-two-top.mp4",
    "stts-half-milli.mp4",
    "stts-huge-count.mp4",
    "tkhd-short.mp4",
    "flac-info-twice.flac",
    "flac-picture-url.flac",
    "mkv-ac3.mkv",
    "mkv-info-twice.mka",
    "mkv-no-blocks.mka",
    "mkv-picture-tag.mka",
    "mkv-whole-scale.mka",
    "ogg-speex.ogg",
    "wav-form-avi.wav",
    "wav-form-short.wav",
    "wav-id3.wav",
    "wav-id3v1.wav",
    "wav-riff-short.wav",
];

/// How many golden files are read.
const READ: usize = 883;

/// A WAVE file of `size` bytes of 8 bit mono samples.
fn wave(size: usize) -> Vec<u8> {
    let data = size - 44;
    let mut file = b"RIFF".to_vec();
    file.extend(u32::try_from(size - 8).unwrap().to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data");
    file.extend(u32::try_from(data).unwrap().to_le_bytes());
    file.resize(size, 0x55);
    file
}

/// Tag detection follows PHP's exact fixed offsets, and a format is read as
/// audio or as video, not as both.
#[test]
fn leaves_tagged_files_at_fixed_offsets_and_the_wrong_kind() {
    assert!(wp_read_audio_metadata(&wave(512), b"").is_ok());
    // Tags only refuse at PHP's fixed offsets, never at arbitrary offsets
    // inside the last 512 bytes.
    for (back, tag) in [
        (128, &b"TAG"[..]),
        (256, b"TAG"),
        (32, b"APETAGEX"),
        (160, b"APETAGEX"),
        (9, b"LYRICSEND"),
        (9, b"LYRICS200"),
        (137, b"LYRICSEND"),
        (137, b"LYRICS200"),
    ] {
        let mut tagged = wave(600);
        let at = tagged.len() - back;
        tagged[at..at + tag.len()].copy_from_slice(tag);
        assert_eq!(
            wp_read_audio_metadata(&tagged, b""),
            Err(Unported),
            "{back} {tag:?}"
        );
        // One byte off the fixed offset is not a tag.
        let mut shifted = wave(600);
        let shift_at = shifted.len() - back - 1;
        shifted[shift_at..shift_at + tag.len()].copy_from_slice(tag);
        assert!(
            wp_read_audio_metadata(&shifted, b"").is_ok(),
            "shifted {back} {tag:?}"
        );
    }
    // Short files (< 143 bytes) check Lyrics3 at offset 6 of the file.
    let mut short_lyrics = wave(100);
    short_lyrics[6..15].copy_from_slice(b"LYRICSEND");
    assert!(untrusted(&short_lyrics));
    assert!(!untrusted(b"short"));
    assert!(untrusted(b"ID3\x03\0\0\0\0\0\0"));
    assert_eq!(
        wp_read_video_metadata(b"ID3\x03ftypisom\0\0\0\0"),
        Err(Unported)
    );
    // `TAG` / `APETAGEX` / `LYRICS` at `len - 40` does not refuse.
    let mut mid = wave(600);
    for tag in [&b"TAG"[..], b"APETAGEX", b"LYRICS"] {
        let at = mid.len() - 40;
        mid[at..at + tag.len()].copy_from_slice(tag);
        assert!(wp_read_audio_metadata(&mid, b"").is_ok(), "{tag:?}");
        mid[at..at + tag.len()].fill(0x55);
    }
    // `s3m` at offset 44 and `mod` (`M.K.`) at offset 1080 preempt later formats.
    let mut s3m = wave(600);
    s3m[44..48].copy_from_slice(b"SCRM");
    assert_eq!(wp_read_audio_metadata(&s3m, b""), Err(Unported));
    let mut mod_file = wave(1200);
    mod_file[1080..1084].copy_from_slice(b"M.K.");
    assert_eq!(wp_read_audio_metadata(&mod_file, b""), Err(Unported));
    for non_mod in [b"M!K!", b"FLT4", b"4CHN"] {
        let mut ok_file = wave(1200);
        ok_file[1080..1084].copy_from_slice(non_mod);
        assert!(wp_read_audio_metadata(&ok_file, b"").is_ok(), "{non_mod:?}");
    }
    let mut mpeg_s3m = [&[0, 0, 1, 0xba][..], &[0; 600]].concat();
    mpeg_s3m[44..48].copy_from_slice(b"SCRM");
    assert_eq!(wp_read_video_metadata(&mpeg_s3m), Err(Unported));

    // Audio-only WebM reaches `matroska::audio` through `wp_read_audio_metadata`.
    let webm_audio = b"\x1a\x45\xdf\xa3\x87\x42\x82\x84webm\x18\x53\x80\x67\x80";
    assert!(wp_read_audio_metadata(webm_audio, b"").is_ok());

    let padded = |head: &[u8]| [head, &[0; 600]].concat();
    let midi = padded(b"MThd");
    let mpeg = padded(&[0, 0, 1, 0xba]);
    assert!(wp_read_audio_metadata(&midi, b"").is_ok());
    assert_eq!(wp_read_video_metadata(&midi), Err(Unported));
    assert!(wp_read_video_metadata(&mpeg).is_ok());
    assert!(wp_read_video_metadata(&padded(&[0, 0, 1, 0xb3])).is_ok());
    assert_eq!(wp_read_audio_metadata(&mpeg, b""), Err(Unported));
    for head in [
        &b"ADIF"[..],
        &[0xff, 0xf1],
        &[0xff, 0xf9],
        &[0xff, 0xf0],
        &[0xff, 0xf8],
    ] {
        assert!(
            wp_read_audio_metadata(&padded(head), b"").is_ok(),
            "{head:?}"
        );
        assert_eq!(wp_read_video_metadata(&padded(head)), Err(Unported));
    }
    assert_eq!(wp_read_audio_metadata(&padded(b"zzzz"), b""), Err(Unported));
}

/// The sums every format shares, the cover's types and the RIFF tables.
#[test]
fn shared_helpers_and_riff_tables() {
    assert_eq!(Num::Int(6).mul(Num::Int(7)), Num::Int(42));
    assert_eq!(
        Num::Int(i64::MAX).mul(Num::Int(2)),
        Num::Float(i64::MAX as f64 * 2.0)
    );
    assert_eq!(Num::Float(2.5).mul(Num::Int(4)), Num::Float(10.0));

    let audio = |channels, rate, bits: Option<i64>| {
        let mut audio = Audio::default();
        audio.set("bitrate", Value::Int(128_000));
        audio.set("channels", Value::Int(channels));
        audio.set("sample_rate", Value::Int(rate));
        if let Some(bits) = bits {
            audio.set("bits_per_sample", Value::Int(bits));
        }
        audio.set_channel_mode();
        audio.set_compression_ratio();
        audio
    };
    for (channels, rate, bits, ratio, mode) in [
        (1, 8_000, None, Some(Value::Int(1)), Some("mono")),
        (1, 8_000, Some(0), Some(Value::Int(1)), Some("mono")),
        (
            2,
            8_000,
            Some(16),
            Some(Value::Float(Float::from_f64(0.5))),
            Some("stereo"),
        ),
        (8, 8_000, Some(2), Some(Value::Int(1)), None),
        (0, 8_000, None, None, None),
        (1, 0, None, None, Some("mono")),
    ] {
        let audio = audio(channels, rate, bits).0;
        assert_eq!(lookup(&audio, "compression_ratio"), ratio.as_ref());
        assert_eq!(lookup(&audio, "channelmode"), mode.map(text).as_ref());
    }
    let mut empty = audio(1, 0, Some(0));
    empty.set("dataformat", text(""));
    empty.clean_up();
    let names: Vec<Key> = empty.0.into_iter().map(|(name, _)| name).collect();
    let kept = ["bitrate", "channels", "sample_rate", "channelmode"];
    assert_eq!(names, kept.map(key));

    let cover = |data: &[u8], mime: &str| {
        let mut entries = Vec::new();
        let (data, mime) = (data.to_vec(), mime.into());
        append_cover(&mut entries, Some(Cover { data, mime })).map(|()| entries.len())
    };
    for mime in ["image/gif", "image/jpeg", "image/png", "image/webp"] {
        assert_eq!(cover(b"x", mime), Ok(1), "{mime}");
    }
    assert_eq!(cover(b"x", "image/bmp"), Err(Unported));
    // PHP's `empty()` of the bytes.
    assert_eq!(cover(b"", "image/bmp"), Ok(0));
    assert_eq!(cover(b"0", "image/png"), Ok(0));

    assert_eq!(tables::wformat_tag(0x0001), "Pulse Code Modulation (PCM)");
    assert_eq!(tables::wformat_tag(0x0003), "IEEE Float");
    assert_eq!(tables::wformat_tag(0xfffe), "WAVE_FORMAT_EXTENSIBLE");
    assert_eq!(tables::wformat_tag(0x9999), "");
    assert_eq!(tables::fourcc_lookup(b"XVID"), "XviD MPEG-4 (www.xvid.org)");
    assert_eq!(tables::fourcc_lookup(b"ZZZZ"), "");
}
