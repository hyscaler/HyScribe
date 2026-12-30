// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{Float, Value, lookup};

use super::*;
use crate::tests::corpus;

fn chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
    out.extend_from_slice(body);
    if body.len() & 1 != 0 {
        out.push(0);
    }
    out
}

fn fmt_body(tag: u16, channels: u16, rate: u32, avg: u32, bits: u16, extra: &[u8]) -> Vec<u8> {
    let align = channels.saturating_mul(bits / 8);
    let mut out = Vec::new();
    out.extend_from_slice(&tag.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&avg.to_le_bytes());
    out.extend_from_slice(&align.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(extra);
    out
}

fn wave(chunks: &[&[u8]], size: Option<u32>) -> Vec<u8> {
    let mut body = b"WAVE".to_vec();
    for part in chunks {
        body.extend_from_slice(part);
    }
    let len = size.unwrap_or_else(|| u32::try_from(body.len()).unwrap());
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&body);
    out
}

fn id3v23(frames: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
    let mut body = Vec::new();
    for &(name, data) in frames {
        body.extend_from_slice(name);
        body.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
        body.extend_from_slice(&[0, 0]);
        body.extend_from_slice(data);
    }
    let len = body.len();
    let sync = [
        ((len >> 21) & 0x7f) as u8,
        ((len >> 14) & 0x7f) as u8,
        ((len >> 7) & 0x7f) as u8,
        (len & 0x7f) as u8,
    ];
    let mut out = b"ID3\x03\x00\x00".to_vec();
    out.extend_from_slice(&sync);
    out.extend_from_slice(&body);
    out
}

/// Non-PCM formats, >2 channels, zero bit depth, streaming RIFF size 0,
/// unknown chunks (`cue `, `smpl`, `cart`, `bext`), and `LIST INFO`.
#[test]
fn reads_extended_formats_channels_and_chunks() {
    // IEEE Float, 6 channels, unknown chunks (`cue `, `smpl`, `cart`, `bext`)
    // and `LIST INFO` with `JUNK` size 0.
    let fmt = chunk(b"fmt ", &fmt_body(3, 6, 48_000, 48_000 * 6 * 4, 32, b""));
    let list_body = [
        &b"INFO"[..],
        &chunk(b"INAM", b"Song\0"),
        &chunk(b"IART", b"Artist\0"),
        &chunk(b"JUNK", b""),
    ]
    .concat();
    let data = chunk(b"data", &vec![0x11; 4800]);
    let file = wave(
        &[
            &fmt,
            &chunk(b"fmt ", &fmt_body(1, 1, 8_000, 8_000, 8, b"")),
            &chunk(b"cue ", &[0; 11]),
            &chunk(b"smpl", &[0; 36]),
            &chunk(b"cart", &[0; 64]),
            &chunk(b"bext", &[0; 602]),
            &chunk(b"JUNK", b""),
            &chunk(b"LIST", b"INFO"),
            &chunk(b"LIST", &list_body),
            &data,
        ],
        Some(0),
    );
    let meta = wav(&file, b"").unwrap();
    assert_eq!(lookup(&meta, "wformattag"), Some(&Value::Int(3)));
    assert_eq!(lookup(&meta, "codec"), Some(&text("IEEE Float")));
    assert_eq!(lookup(&meta, "channels"), Some(&Value::Int(6)));
    assert_eq!(lookup(&meta, "sample_rate"), Some(&Value::Int(48_000)));
    assert_eq!(lookup(&meta, "bitrate"), Some(&Value::Int(9_216_000)));
    assert_eq!(lookup(&meta, "bits_per_sample"), Some(&Value::Int(32)));
    assert_eq!(lookup(&meta, "lossless"), Some(&Value::Bool(false)));
    assert_eq!(lookup(&meta, "channelmode"), None);
    assert_eq!(lookup(&meta, "compression_ratio"), Some(&Value::Int(1)));
    // WordPress does not copy `LIST INFO` into attachment metadata.
    assert_eq!(lookup(&meta, "title"), None);
    assert_eq!(lookup(&meta, "artist"), None);

    // WAVE_FORMAT_EXTENSIBLE (0xFFFE), 2 channels, bits_per_sample == 0 with
    // nonzero bitrate (compression ratio falls back to 16 bits).
    let ext = chunk(
        b"fmt ",
        &fmt_body(0xfffe, 2, 44_100, 88_200, 0, &[0x16, 0, 0, 0]),
    );
    let ext_wav = wave(&[&ext, &chunk(b"data", &[0x22; 400])], None);
    let meta = wav(&ext_wav, b"").unwrap();
    assert_eq!(lookup(&meta, "wformattag"), Some(&Value::Int(0xfffe)));
    assert_eq!(
        lookup(&meta, "codec"),
        Some(&text("WAVE_FORMAT_EXTENSIBLE"))
    );
    assert_eq!(lookup(&meta, "bits_per_sample"), None);
    assert_eq!(lookup(&meta, "channelmode"), Some(&text("stereo")));
    assert_eq!(
        lookup(&meta, "compression_ratio"),
        Some(&Value::Float(Float::from_f64(0.5)))
    );

    // Unknown `wFormatTag` gets empty `codec`, and `data` at EOF gives no
    // length fields.
    let unk = chunk(b"fmt ", &fmt_body(0x9999, 1, 8_000, 8_000, 8, b""));
    let eof_data = wave(&[&unk, b"data\0\0\0\0"], None);
    let meta = wav(&eof_data, b"").unwrap();
    assert_eq!(lookup(&meta, "codec"), Some(&text("")));
    assert_eq!(lookup(&meta, "length"), None);
    assert_eq!(lookup(&meta, "length_formatted"), None);

    // Non-`JUNK` zero-length chunk stops parsing cleanly (like PHP); PCM
    // without `data` is not lossless, and 2 trailing bytes break cleanly.
    let pcm_fmt = chunk(b"fmt ", &fmt_body(1, 1, 8_000, 8_000, 8, b""));
    let stopped = wave(
        &[
            &pcm_fmt,
            &chunk(b"fact", b""),
            &chunk(b"data", &[0x11; 100]),
        ],
        None,
    );
    let meta = wav(&stopped, b"").unwrap();
    assert_eq!(lookup(&meta, "lossless"), Some(&Value::Bool(false)));
    let tail_two = wave(&[&pcm_fmt, b"JU"], None);
    assert!(wav(&tail_two, b"").is_ok());

    // Zero bitrate stops after `wformattag`, before the tag; zero channels or sample rate
    // omits `compression_ratio`.
    let zero_br = wave(
        &[
            &chunk(b"fmt ", &fmt_body(1, 1, 8_000, 0, 8, b"")),
            &chunk(b"id3 ", &id3v23(&[(b"TIT2", b"\0Title")])),
        ],
        None,
    );
    let meta = wav(&zero_br, b"").unwrap();
    assert_eq!(lookup(&meta, "title"), None);
    assert_eq!(lookup(&meta, "wformattag"), Some(&Value::Int(1)));
    assert_eq!(lookup(&meta, "bitrate"), None);
    for (ch, rate) in [(0, 8_000), (1, 0)] {
        let body = fmt_body(1, ch, rate, 8_000, 8, b"");
        let f = wave(&[&chunk(b"fmt ", &body)], None);
        assert_eq!(lookup(&wav(&f, b"").unwrap(), "compression_ratio"), None);
    }
}

/// Embedded `id3 ` (`ID3 `, `tag `) chunks are parsed as ID3v2 and added to
/// attachment metadata, including `APIC` covers; invalid non-ID3 chunks pass.
#[test]
fn reads_embedded_id3_chunks_with_precedence() {
    let fmt = chunk(b"fmt ", &fmt_body(1, 1, 22_050, 44_100, 16, b""));
    let data = chunk(b"data", &[0x11; 200]);
    let jpeg = corpus("small.jpg");
    let mut apic = vec![0u8];
    apic.extend_from_slice(b"image/jpeg\0\x03\0");
    apic.extend_from_slice(&jpeg);
    let tag_low = id3v23(&[(b"TIT2", b"\0Low Title"), (b"APIC", &apic)]);
    let tag_cap = id3v23(&[(b"TIT2", b"\0Cap Title")]);
    let tag_bad = id3v23(&[(b"TIT2", b"\0Tag Title")]);

    // `id3 ` wins over `ID3 ` and `tag `, and carries `APIC` width/height.
    let both = wave(
        &[
            &fmt,
            &data,
            &chunk(b"tag ", &tag_bad),
            &chunk(b"ID3 ", &tag_cap),
            &chunk(b"id3 ", &tag_low),
        ],
        None,
    );
    let meta = wav(&both, b"").unwrap();
    assert_eq!(lookup(&meta, "title"), Some(&text("Low Title")));
    let Some(Value::Array(image)) = lookup(&meta, "image") else {
        panic!("expected embedded APIC image");
    };
    assert_eq!(lookup(image, "mime"), Some(&text("image/jpeg")));
    assert!(lookup(image, "width").is_some());

    // `ID3 ` wins over `tag ` when `id3 ` is absent.
    let cap_only = wave(
        &[
            &fmt,
            &data,
            &chunk(b"tag ", &tag_bad),
            &chunk(b"ID3 ", &tag_cap),
        ],
        None,
    );
    assert_eq!(
        lookup(&wav(&cap_only, b"").unwrap(), "title"),
        Some(&text("Cap Title"))
    );

    // `tag ` is used when neither `id3 ` nor `ID3 ` is present.
    let tag_only = wave(&[&fmt, &data, &chunk(b"tag ", &tag_bad)], None);
    assert_eq!(
        lookup(&wav(&tag_only, b"").unwrap(), "title"),
        Some(&text("Tag Title"))
    );

    // Non-ID3 bytes in an `id3 ` chunk leave the file readable without tags.
    let dummy = wave(&[&fmt, &data, &chunk(b"id3 ", b"not-id3")], None);
    assert_eq!(lookup(&wav(&dummy, b"").unwrap(), "title"), None);

    // Unported ID3v2 version inside `id3 ` stays `Unported`.
    let bad_id3 = chunk(b"id3 ", b"ID3\x02\0\0\0\0\0\0");
    let bad_v2 = wave(&[&fmt, &data, &bad_id3], None);
    assert_eq!(wav(&bad_v2, b""), Err(Unported));
}

/// Refuses unported codecs, embedded MP3/AC-3/DTS/WavPack payloads, malformed
/// `LIST` chunks, trailing RIFF/DIVXTAG blocks, and chunk-count floods.
#[test]
fn refuses_embedded_streams_and_hostile_chunks() {
    assert_eq!(wav(b"RIFF\x04\0\0\0AVI ", b""), Err(Unported));
    let fmt = chunk(b"fmt ", &fmt_body(1, 1, 22_050, 44_100, 16, b""));
    // LiteWave and AC-3 `wFormatTag`.
    for tag in [0x08aeu16, 0x2000] {
        let f = chunk(b"fmt ", &fmt_body(tag, 1, 22_050, 44_100, 16, b""));
        let file = wave(&[&f, &chunk(b"data", &[0x11; 64])], None);
        assert_eq!(wav(&file, b""), Err(Unported), "{tag:#x}");
    }
    // Embedded audio signatures at the start of `data`.
    for payload in [
        &[0xff, 0xfb, 0x90, 0x00, 0, 0, 0, 0, 0, 0][..],
        &[0xff, 0xfb, 0x00, 0x00],
        &[0xff, 0xfb, 0xeb, 0x00],
        b"\x0b\x77\0\0\0\0\0\0\0\0",
        b"\0\0\0\0\0\0\0\0\x77\x0b",
        b"\x7f\xfe\x80\x01\0\0\0\0",
        b"\xfe\x7f\x01\x80\0\0\0\0",
        b"\x1f\xff\xe8\x00\0\0\0\0",
        b"\xff\x1f\x00\xe8\0\0\0\0",
        b"wvpk\x10\0\0\0",
    ] {
        let file = wave(&[&fmt, &chunk(b"data", payload)], None);
        assert_eq!(wav(&file, b""), Err(Unported), "{payload:?}");
    }
    // A reserved rate (`0x1c`) or bitrate (`0xf0`) starts no MP3 frame.
    for ok_payload in [&[0xff, 0xfb, 0x1c, 0x00][..], &[0xff, 0xfb, 0xec, 0x00]] {
        let file = wave(&[&fmt, &chunk(b"data", ok_payload)], None);
        assert!(wav(&file, b"").is_ok(), "{ok_payload:?}");
    }
    // A `fmt ` chunk the file ends before.
    assert_eq!(wav(&wave(&[b"fmt \x10\0\0\0"], None), b""), Err(Unported));
    // Malformed `LIST` chunks.
    let small_data = chunk(b"data", &[1; 16]);
    let short_list = wave(&[&fmt, b"LIST\x02\0\0\0INFO", &small_data], None);
    assert_eq!(wav(&short_list, b""), Err(Unported));
    let eof_list = wave(&[&fmt, b"LIST\x04\0\0\0IN"], None);
    assert_eq!(wav(&eof_list, b""), Err(Unported));
    let eof_sub_id = wave(&[&fmt, b"LIST\x08\0\0\0INFOab"], None);
    assert_eq!(wav(&eof_sub_id, b""), Err(Unported));
    let eof_sub_len = wave(&[&fmt, b"LIST\x0c\0\0\0INFOINAM\x04"], None);
    assert_eq!(wav(&eof_sub_len, b""), Err(Unported));
    for bad_list in [
        b"movi".to_vec(),
        b"REC ".to_vec(),
        b"fmt ".to_vec(),
        b"data".to_vec(),
        b"id3 ".to_vec(),
        b"ID3 ".to_vec(),
        b"tag ".to_vec(),
        [&b"INFO"[..], &chunk(b"LIST", b"INFO")].concat(),
        [&b"INFO"[..], &chunk(b"data", &[1; 8])].concat(),
        [&b"INFO"[..], &chunk(b"INAM", b"")].concat(),
        b"INFOabc".to_vec(),
        b"INFOINAM\x04\0".to_vec(),
        b"INFOINAM\x20\0\0\0hi".to_vec(),
    ] {
        let bad_chunk = chunk(b"LIST", &bad_list);
        let file = wave(&[&fmt, &bad_chunk, &small_data], None);
        assert_eq!(wav(&file, b""), Err(Unported), "{bad_list:?}");
    }
    // Second empty `data` chunk, and partial 6-byte chunk header at EOF.
    let two_empty = wave(&[&fmt, &chunk(b"data", &[1; 8]), b"data\0\0\0\0"], None);
    assert_eq!(wav(&two_empty, b""), Err(Unported));
    let partial_hdr = wave(&[&fmt, &chunk(b"data", &[1; 8]), b"JUNK\x01\0"], None);
    assert_eq!(wav(&partial_hdr, b""), Err(Unported));
    // Trailing RIFF / AMV / JUNK / IDVX / DIVXTAG after declared RIFF size.
    for tail in [
        b"RIFF\x04\0\0\0WAVE".to_vec(),
        b"AMV \x04\0\0\0xxxx".to_vec(),
        b"JUNK\x04\0\0\0xxxx".to_vec(),
        b"IDVX\x04\0\0\0xxxx".to_vec(),
        [&[0u8; 121][..], b"DIVXTAG"].concat(),
    ] {
        let mut file = wave(&[&fmt], None);
        file.extend_from_slice(&tail);
        assert_eq!(wav(&file, b""), Err(Unported));
    }
    // Trailing non-DIVXTAG 128-byte tail, 129-byte DIVXTAG tail, and a `RIFF`
    // after `data` has already reached `next` are not refused.
    for ok_tail in [vec![0u8; 128], [&[0u8; 122][..], b"DIVXTAG"].concat()] {
        let mut file = wave(&[&fmt], None);
        file.extend_from_slice(&ok_tail);
        assert!(wav(&file, b"").is_ok());
    }
    let mut after_data = wave(&[&fmt, &chunk(b"data", &[1; 8])], None);
    after_data.extend_from_slice(b"RIFF\x04\0\0\0WAVE");
    assert!(wav(&after_data, b"").is_ok());
    // Trailing `RIFF` before a second `data` chunk's end (declared RIFF size
    // shorter than `data[1]`'s end) is refused.
    let mut with_tail = wave(
        &[&fmt, &chunk(b"data", &[1; 8]), &chunk(b"data", &[2; 32])],
        Some(56),
    );
    with_tail[64..68].copy_from_slice(b"RIFF");
    assert_eq!(wav(&with_tail, b""), Err(Unported));
    // `fmt ` chunk of `MAX_FMT` bytes is skipped as PHP skips it (`< 1 MiB`),
    // even when followed by a smaller `fmt ` chunk; `MAX_FMT - 2` bytes is read.
    let huge_fmt = chunk(b"fmt ", &vec![0u8; MAX_FMT]);
    let big_file = wave(&[&huge_fmt, &fmt], None);
    assert_eq!(lookup(&wav(&big_file, b"").unwrap(), "wformattag"), None);
    let mut just_under = fmt_body(1, 1, 22_050, 44_100, 16, b"");
    just_under.resize(MAX_FMT - 2, 0);
    let under_file = wave(&[&chunk(b"fmt ", &just_under)], None);
    assert_eq!(
        lookup(&wav(&under_file, b"").unwrap(), "wformattag"),
        Some(&Value::Int(1))
    );
    // Chunk count boundary: `MAX_CHUNKS` passes, `MAX_CHUNKS + 1` fails.
    let junk = chunk(b"JUNK", b"");
    let ok_chunks = wave(&vec![junk.as_slice(); MAX_CHUNKS], None);
    assert!(wav(&ok_chunks, b"").is_ok());
    let too_many = wave(&vec![junk.as_slice(); MAX_CHUNKS + 1], None);
    assert_eq!(wav(&too_many, b""), Err(Unported));
    // `MAX_CHUNKS` boundary inside a `LIST` chunk: `MAX_CHUNKS - 1` subchunks
    // (total `MAX_CHUNKS`) pass, `MAX_CHUNKS` subchunks fail.
    let mut list_ok = b"INFO".to_vec();
    for _ in 0..(MAX_CHUNKS - 1) {
        list_ok.extend_from_slice(&junk);
    }
    assert!(wav(&wave(&[&chunk(b"LIST", &list_ok)], None), b"").is_ok());
    list_ok.extend_from_slice(&junk);
    assert_eq!(
        wav(&wave(&[&chunk(b"LIST", &list_ok)], None), b""),
        Err(Unported)
    );
}
