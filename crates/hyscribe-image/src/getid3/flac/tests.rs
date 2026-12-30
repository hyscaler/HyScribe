// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{Float, Value, base64_encode, lookup};

use super::*;

fn block(kind: u8, last: bool, body: &[u8]) -> Vec<u8> {
    let len = body.len();
    let mut out = vec![
        kind | if last { 0x80 } else { 0 },
        ((len >> 16) & 0xff) as u8,
        ((len >> 8) & 0xff) as u8,
        (len & 0xff) as u8,
    ];
    out.extend_from_slice(body);
    out
}

fn streaminfo(rate: u32, channels: u8, bits: u8, samples: u64) -> Vec<u8> {
    let word = (u64::from(rate) << 44)
        | (u64::from(channels - 1) << 41)
        | (u64::from(bits - 1) << 36)
        | (samples & 0x000f_ffff_ffff);
    let mut body = vec![0u8; 34];
    body[10..18].copy_from_slice(&word.to_be_bytes());
    body
}

fn vorbis_comment(vendor: &[u8], comments: &[&[u8]]) -> Vec<u8> {
    let mut out = u32::try_from(vendor.len()).unwrap().to_le_bytes().to_vec();
    out.extend_from_slice(vendor);
    out.extend_from_slice(&u32::try_from(comments.len()).unwrap().to_le_bytes());
    for c in comments {
        out.extend_from_slice(&u32::try_from(c.len()).unwrap().to_le_bytes());
        out.extend_from_slice(c);
    }
    out
}

fn picture_block(mime: &[u8], descr: &[u8], data: &[u8]) -> Vec<u8> {
    let mut out = 3u32.to_be_bytes().to_vec();
    out.extend_from_slice(&u32::try_from(mime.len()).unwrap().to_be_bytes());
    out.extend_from_slice(mime);
    out.extend_from_slice(&u32::try_from(descr.len()).unwrap().to_be_bytes());
    out.extend_from_slice(descr);
    out.extend_from_slice(&[0u8; 16]);
    out.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
    out.extend_from_slice(data);
    out
}

fn build(blocks: &[Vec<u8>], audio: &[u8]) -> Vec<u8> {
    let mut out = b"fLaC".to_vec();
    for b in blocks {
        out.extend_from_slice(b);
    }
    out.extend_from_slice(audio);
    out
}

/// Exact FLAC metadata: integer vs float playtime/bitrate, `avdataoffset`
/// before `STREAMINFO`, `reference ` stripping, channels > 2, zero samples,
/// and non-streaminfo blocks passed over.
#[test]
fn reads_flac_streaminfo_and_vendor() {
    // 44100 Hz, 2ch, 16-bit, 44100 samples (exact 1s int playtime -> int bitrate).
    // Place PADDING (20 bytes -> 24 bytes with header, end at offset 28) before
    // STREAMINFO so avdataoffset is 28 when STREAMINFO runs.
    let pad = block(1, false, &[0; 20]);
    let si = block(0, false, &streaminfo(44_100, 2, 16, 44_100));
    let vc = block(
        4,
        false,
        &vorbis_comment(b"reference libFLAC 1.4.3", &[b"TITLE=Track One"]),
    );
    let app = block(2, false, b"ATCHdata");
    let seek = block(3, false, &[0xff; 18]);
    let cue = block(5, false, &[0; 16]);
    let reserved = block(7, true, &[0; 4]);
    let file = build(&[pad, si, vc, app, seek, cue, reserved], &[0xaa; 100]);
    let meta = flac(&file).unwrap();
    let expected_bytes = (file.len() - 28) as i64;
    let expected_br = expected_bytes * 8;
    assert_eq!(lookup(&meta, "dataformat"), Some(&text("flac")));
    assert_eq!(lookup(&meta, "bitrate_mode"), Some(&text("vbr")));
    assert_eq!(lookup(&meta, "lossless"), Some(&Value::Bool(true)));
    assert_eq!(lookup(&meta, "sample_rate"), Some(&Value::Int(44_100)));
    assert_eq!(lookup(&meta, "channels"), Some(&Value::Int(2)));
    assert_eq!(lookup(&meta, "bits_per_sample"), Some(&Value::Int(16)));
    assert_eq!(lookup(&meta, "bitrate"), Some(&Value::Int(expected_br)));
    assert_eq!(lookup(&meta, "encoder"), Some(&text("libFLAC 1.4.3")));
    assert_eq!(lookup(&meta, "channelmode"), Some(&text("stereo")));
    let ratio = expected_br as f64 / (2.0 * 44_100.0 * 16.0);
    assert_eq!(
        lookup(&meta, "compression_ratio"),
        Some(&Value::Float(Float::from_f64(ratio)))
    );
    assert_eq!(lookup(&meta, "fileformat"), Some(&text("flac")));
    assert_eq!(
        lookup(&meta, "filesize"),
        Some(&Value::Int(file.len() as i64))
    );
    assert_eq!(lookup(&meta, "mime_type"), Some(&text("audio/flac")));
    assert_eq!(lookup(&meta, "length"), Some(&Value::Int(1)));
    assert_eq!(lookup(&meta, "length_formatted"), Some(&text("0:01")));
    // WordPress does not copy Vorbis text comments into attachment metadata.
    assert_eq!(lookup(&meta, "title"), None);

    // 6 channels and zero samples: no `channelmode`, `bitrate`, `compression_ratio`,
    // `length`, or `encoder` when vendor is `"0"`.
    let zero_si = block(0, false, &streaminfo(48_000, 6, 24, 0));
    let zero_vc = block(4, true, &vorbis_comment(b"0", &[]));
    let zero_file = build(&[zero_si, zero_vc], &[0; 16]);
    let meta = flac(&zero_file).unwrap();
    assert_eq!(lookup(&meta, "channels"), Some(&Value::Int(6)));
    assert_eq!(lookup(&meta, "bits_per_sample"), Some(&Value::Int(24)));
    assert_eq!(lookup(&meta, "channelmode"), None);
    assert_eq!(lookup(&meta, "bitrate"), None);
    assert_eq!(lookup(&meta, "compression_ratio"), None);
    assert_eq!(lookup(&meta, "encoder"), None);
    assert_eq!(lookup(&meta, "length"), None);
}

/// Embedded `0x06 PICTURE` blocks and Vorbis `METADATA_BLOCK_PICTURE` /
/// `COVERART` comments, including empty-data filtering and precedence.
#[test]
fn reads_flac_pictures_and_precedence() {
    let si = block(0, false, &streaminfo(22_050, 1, 16, 22_050));
    // Empty `0x06 PICTURE` is skipped in favor of the second non-empty `0x06`.
    let empty_pic = block(6, false, &picture_block(b"image/png", b"", b""));
    let png_pic = block(6, false, &picture_block(b"image/png", b"front", b"PNG!"));
    let jpg_pic = block(6, true, &picture_block(b"image/jpeg", b"back", b"JPG!"));
    let file = build(&[si.clone(), empty_pic.clone(), png_pic, jpg_pic], &[0; 32]);
    let meta = flac(&file).unwrap();
    let Some(Value::Array(img)) = lookup(&meta, "image") else {
        panic!("expected image");
    };
    assert_eq!(lookup(img, "data"), Some(&text("PNG!")));
    assert_eq!(lookup(img, "mime"), Some(&text("image/png")));

    // `0x06` empty picture BEFORE `VORBIS_COMMENT` with `METADATA_BLOCK_PICTURE`:
    // PHP copies `PICTURE[0]` (the empty one) into `comments['picture'][0]`,
    // so WordPress emits no `image`.
    let mbp_val = [
        b"METADATA_BLOCK_PICTURE=".as_slice(),
        base64_encode(&picture_block(b"image/jpeg", b"", b"JPGDATA")).as_bytes(),
    ]
    .concat();
    let vc_mbp = block(4, true, &vorbis_comment(b"enc", &[&mbp_val]));
    let file_empty_first = build(&[si.clone(), empty_pic, vc_mbp.clone()], &[0; 16]);
    assert_eq!(lookup(&flac(&file_empty_first).unwrap(), "image"), None);

    // `METADATA_BLOCK_PICTURE` alone sets the cover image.
    let file_mbp = build(&[si.clone(), vc_mbp], &[0; 16]);
    let meta = flac(&file_mbp).unwrap();
    let Some(Value::Array(img)) = lookup(&meta, "image") else {
        panic!("expected METADATA_BLOCK_PICTURE image");
    };
    assert_eq!(lookup(img, "data"), Some(&text("JPGDATA")));
    assert_eq!(lookup(img, "mime"), Some(&text("image/jpeg")));

    // Unsupported MIME (`-->` URL picture) stays `Unported`.
    let url_pic = block(6, true, &picture_block(b"-->", b"", b"http://x"));
    assert_eq!(flac(&build(&[si, url_pic], &[0; 8])), Err(Unported));
}

/// Edge cases and hostile inputs: truncated blocks, zero-length blocks,
/// misaligned `PICTURE`, repeated blocks, `sample_rate == 0`, `MAX_BLOCKS`, and
/// `matroska_flac`.
#[test]
fn handles_edge_cases_and_hostile_flac() {
    assert!(matroska_flac(b"xxxx").is_err());
    // `fLaC` header alone or with truncated block length stops cleanly.
    assert!(flac(b"fLaC").is_ok());
    assert!(flac(b"fLaC\x80\x00\x00\x10short").is_ok());
    // Zero-length known blocks (up to type 6) continue; last stops; reserved breaks.
    let si = block(0, true, &streaminfo(22_050, 1, 16, 22_050));
    let z_pad = block(1, false, b"");
    let z_pic = block(6, false, b"");
    let z_last = block(1, true, b"");
    let z_res = block(7, false, b"");
    let with_zeros = flac(&build(&[z_pad, z_pic, si.clone()], &[0; 8])).unwrap();
    assert!(lookup(&with_zeros, "sample_rate").is_some());
    assert!(lookup(&flac(&build(&[z_last], &[])).unwrap(), "sample_rate").is_none());
    assert!(lookup(&flac(&build(&[z_res, si], &[])).unwrap(), "sample_rate").is_none());

    // Short `STREAMINFO`, `sample_rate == 0`, bad `VORBIS_COMMENT`, bad `PICTURE` -> `Unported`.
    let short_si = build(&[block(0, true, &[0; 20])], &[]);
    assert_eq!(flac(&short_si), Err(Unported));
    assert_eq!(
        flac(&build(&[block(0, true, &streaminfo(0, 1, 16, 10))], &[])),
        Err(Unported)
    );
    assert_eq!(flac(&build(&[block(4, true, b"bad")], &[])), Err(Unported));
    assert_eq!(flac(&build(&[block(6, true, b"bad")], &[])), Err(Unported));
    // `PICTURE` block truncation at every length field, and trailing byte check.
    let mut pic_extra = picture_block(b"image/png", b"", b"ok");
    pic_extra.push(0);
    assert!(parse_picture(&pic_extra, false).is_ok());
    assert_eq!(parse_picture(&pic_extra, true).err(), Some(Unported));
    for short in [
        b"short".as_slice(),
        b"\0\0\0\x03\0\0\0\x10img",
        b"\0\0\0\x03\0\0\0\x01a",
        b"\0\0\0\x03\0\0\0\x01a\0\0\0\0\0\0",
        b"\0\0\0\x03\0\0\0\x01a\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x10ab",
    ] {
        assert_eq!(
            parse_picture(short, true).err(),
            Some(Unported),
            "{short:?}"
        );
    }
    assert_eq!(strip_reference(b"my reference lib"), b"my lib");

    // PHP mixes two `STREAMINFO` or two `VORBIS_COMMENT` blocks.
    let si = block(0, false, &streaminfo(22_050, 1, 16, 22_050));
    let vc = block(4, false, &vorbis_comment(b"enc", &[]));
    for twice in [&si, &vc] {
        let file = build(&[twice.clone(), twice.clone()], &[]);
        assert_eq!(flac(&file), Err(Unported));
    }
    // A comment named `picture` takes the picture's place.
    let named = block(4, true, &vorbis_comment(b"enc", &[b" Picture =x"]));
    assert_eq!(flac(&build(&[si, named], &[])), Err(Unported));

    // The highest rate of 20 bits, and the sample count's highest bit.
    let high = streaminfo(0xf_ffff, 8, 32, 1 << 35);
    let meta = flac(&build(&[block(0, true, &high)], &[])).unwrap();
    assert_eq!(lookup(&meta, "sample_rate"), Some(&Value::Int(1_048_575)));
    assert_eq!(lookup(&meta, "channels"), Some(&Value::Int(8)));
    assert_eq!(lookup(&meta, "bits_per_sample"), Some(&Value::Int(32)));
    assert_eq!(lookup(&meta, "length"), Some(&Value::Int(32_768)));

    // `MAX_BLOCKS` boundary: 1024 blocks succeed, 1025 fail.
    let mut ok_blocks = vec![block(1, false, &[0]); MAX_BLOCKS - 1];
    ok_blocks.push(block(1, true, &[0]));
    assert!(flac(&build(&ok_blocks, &[])).is_ok());
    let mut bad_blocks = vec![block(1, false, &[0]); MAX_BLOCKS];
    bad_blocks.push(block(1, true, &[0]));
    assert_eq!(flac(&build(&bad_blocks, &[])), Err(Unported));

    // `matroska_flac` omits `bitrate`, `channelmode`, and `compression_ratio`.
    let mkv_priv = build(
        &[
            block(0, false, &streaminfo(48_000, 2, 16, 48_000)),
            block(4, true, &vorbis_comment(b"reference enc", &[])),
        ],
        &[],
    );
    let audio = matroska_flac(&mkv_priv).unwrap().0;
    assert_eq!(lookup(&audio, "sample_rate"), Some(&Value::Int(48_000)));
    assert_eq!(lookup(&audio, "encoder"), Some(&text("enc")));
    assert_eq!(lookup(&audio, "bitrate"), None);
    assert_eq!(lookup(&audio, "channelmode"), None);
    assert_eq!(lookup(&audio, "compression_ratio"), None);
}
