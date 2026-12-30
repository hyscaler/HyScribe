// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{Float, Value, lookup};

use super::*;
use crate::tests::corpus;

fn vint_len(n: usize) -> Vec<u8> {
    if n < 0x7f {
        vec![0x80 | (n as u8)]
    } else if n < 0x3fff {
        vec![0x40 | ((n >> 8) as u8), (n & 0xff) as u8]
    } else {
        vec![
            0x20 | ((n >> 16) as u8),
            ((n >> 8) & 0xff) as u8,
            (n & 0xff) as u8,
        ]
    }
}

fn elem(raw_id: &[u8], body: &[u8]) -> Vec<u8> {
    [raw_id, &vint_len(body.len()), body].concat()
}

fn elem_unknown(raw_id: &[u8], body: &[u8]) -> Vec<u8> {
    [
        raw_id,
        &[0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
        body,
    ]
    .concat()
}

fn ebml_header(doctype: &[u8]) -> Vec<u8> {
    let body = [
        elem(&[0x42, 0x86], &[1]), // EBMLVersion (skipped)
        elem(&[0x42, 0x82], doctype),
    ]
    .concat();
    elem(&[0x1a, 0x45, 0xdf, 0xa3], &body)
}

fn info_elem(scale: Option<u64>, duration_f32: Option<f32>, date_utc: Option<u64>) -> Vec<u8> {
    let mut body = elem(&[0x4d, 0x80], b"app"); // MuxingApp (skipped)
    if let Some(s) = scale {
        body.extend_from_slice(&elem(&[0x2a, 0xd7, 0xb1], &s.to_be_bytes()));
    }
    if let Some(d) = duration_f32 {
        body.extend_from_slice(&elem(&[0x44, 0x89], &d.to_be_bytes()));
    }
    if let Some(dt) = date_utc {
        body.extend_from_slice(&elem(&[0x44, 0x61], &dt.to_be_bytes()));
    }
    elem(&[0x15, 0x49, 0xa9, 0x66], &body)
}

fn video_track(
    num: u8,
    uid: &[u8],
    default: bool,
    codec: (&[u8], Option<&[u8]>, Option<&[u8]>),
    size: (u16, u16),
) -> Vec<u8> {
    let (codec_id, codec_name, codec_private) = codec;
    let (w, h) = size;
    let mut body = [
        elem(&[0xd7], &[num]),
        elem(&[0x73, 0xc5], uid),
        elem(&[0x83], &[1]),
        elem(&[0x88], &[u8::from(default)]),
        elem(&[0x86], codec_id),
        elem(&[0x9c], &[0]), // FlagLacing (skipped)
    ]
    .concat();
    if let Some(name) = codec_name {
        body.extend_from_slice(&elem(&[0x25, 0x86, 0x88], name));
    }
    if let Some(cp) = codec_private {
        body.extend_from_slice(&elem(&[0x63, 0xa2], cp));
    }
    let vsub = [
        elem(&[0xb0], &w.to_be_bytes()),
        elem(&[0xba], &h.to_be_bytes()),
        elem(&[0x9a], &[0]), // FlagInterlaced (skipped)
    ]
    .concat();
    body.extend_from_slice(&elem(&[0xe0], &vsub));
    elem(&[0xae], &body)
}

fn audio_track(
    num: u8,
    uid: Option<&[u8]>,
    default: bool,
    codec: (&[u8], Option<&[u8]>, Option<&[u8]>),
    fmt: (f32, u8, Option<u8>),
) -> Vec<u8> {
    let (codec_id, codec_name, codec_private) = codec;
    let (rate, channels, bit_depth) = fmt;
    let mut body = [
        elem(&[0xd7], &[num]),
        elem(&[0x83], &[2]),
        elem(&[0x88], &[u8::from(default)]),
        elem(&[0x86], codec_id),
        elem(&[0x22, 0xb5, 0x9c], b"eng\0"),
    ]
    .concat();
    if let Some(u) = uid {
        body.extend_from_slice(&elem(&[0x73, 0xc5], u));
    }
    if let Some(name) = codec_name {
        body.extend_from_slice(&elem(&[0x25, 0x86, 0x88], name));
    }
    if let Some(cp) = codec_private {
        body.extend_from_slice(&elem(&[0x63, 0xa2], cp));
    }
    let mut asub = [
        elem(&[0xb5], &rate.to_be_bytes()),
        elem(&[0x9f], &[channels]),
        elem(&[0x78, 0xb5], &rate.to_be_bytes()), // OutputSamplingFrequency (skipped)
    ]
    .concat();
    if let Some(bits) = bit_depth {
        asub.extend_from_slice(&elem(&[0x62, 0x64], &[bits]));
    }
    body.extend_from_slice(&elem(&[0xe1], &asub));
    elem(&[0xae], &body)
}

fn simple_tag(name: &[u8], value: &[u8], nested: &[Vec<u8>]) -> Vec<u8> {
    let mut body = [
        elem(&[0x45, 0xa3], name),
        elem(&[0x44, 0x87], value),
        elem(&[0x44, 0x84], &[1]), // TagDefault (skipped)
    ]
    .concat();
    for child in nested {
        body.extend_from_slice(child);
    }
    elem(&[0x67, 0xc8], &body)
}

fn tag_elem(track_uid: Option<&[u8]>, simple_tags: &[Vec<u8>]) -> Vec<u8> {
    let mut body = Vec::new();
    if let Some(uid) = track_uid {
        let targets = [
            elem(&[0x68, 0xca], &[50]), // TargetTypeValue (skipped)
            elem(&[0x63, 0xc5], uid),
        ]
        .concat();
        body.extend_from_slice(&elem(&[0x63, 0xc0], &targets));
    }
    for st in simple_tags {
        body.extend_from_slice(st);
    }
    body.extend_from_slice(&elem(&[0xec], &[0])); // Void (skipped)
    elem(&[0x73, 0x73], &body)
}

fn simple_block(track: u8, flags: u8, payload: &[u8]) -> Vec<u8> {
    let mut body = vec![0x80 | track, 0, 0, flags];
    body.extend_from_slice(payload);
    elem(&[0xa3], &body)
}

fn cluster(timecode: u32, children: &[Vec<u8>]) -> Vec<u8> {
    let mut body = elem(&[0xe7], &timecode.to_be_bytes());
    for c in children {
        body.extend_from_slice(c);
    }
    elem(&[0x1f, 0x43, 0xb6, 0x75], &body)
}

/// Helper tests: EBML primitives, `trim_null`, `be_uint`, `be_float`,
/// `parse_creation_time`, and `codec_common_name`.
#[test]
fn parses_ebml_primitives_and_dates() {
    assert_eq!(codec_common_name(b"V_VP8"), b"vp8");
    assert_eq!(codec_common_name(b"V_VP9"), b"V_VP9");
    assert_eq!(trim_null(b"\0\0webm\0"), b"webm");
    assert_eq!(trim_null(b"\0\0"), b"");
    assert_eq!(be_uint(&[1, 0]), Ok(256));
    assert_eq!(be_uint(&[1, 1]), Ok(257));
    assert_eq!(
        be_uint(&[0x7f, 0, 0, 0, 0, 0, 0, 1]),
        Ok(0x7f00_0000_0000_0001)
    );
    assert_eq!(be_uint(&[]), Err(Unported));
    assert_eq!(be_uint(&[0; 9]), Err(Unported));
    assert_eq!(be_uint(&[0x80, 0, 0, 0, 0, 0, 0, 0]), Err(Unported));
    assert_eq!(be_float(&[]), Err(Unported));
    assert_eq!(be_float(&1.5f32.to_be_bytes()), Ok(1.5));
    assert_eq!(be_float(&2.25f64.to_be_bytes()), Ok(2.25));
    assert_eq!(be_float(&[0, 0]), Err(Unported));
    assert_eq!(be_float(&f32::NAN.to_be_bytes()), Err(Unported));
    assert_eq!(be_float(&f64::INFINITY.to_be_bytes()), Err(Unported));
    // ISO 8601 creation_time with and without fractional seconds.
    assert_eq!(
        parse_creation_time(b"2026-01-15T12:34:56Z"),
        Ok(1_768_480_496)
    );
    assert_eq!(
        parse_creation_time(b"2026-01-15T12:34:56.000000Z"),
        Ok(1_768_480_496)
    );
    assert_eq!(
        parse_creation_time(b"2026-01-15T12:34:56.5+02:00"),
        Ok(1_768_480_496 - 7200)
    );
    assert_eq!(parse_creation_time(&[0xff]), Err(Unported));
    assert_eq!(parse_creation_time(b"not-a-date"), Err(Unported));
    assert_eq!(parse_creation_time(b"2026-99-99T12:34:56Z"), Err(Unported));
    assert_eq!(parse_creation_time(b"2026-01-15T12:34:56.Z"), Err(Unported));
    assert_eq!(
        parse_creation_time(b"2026-01-15T12:34:56.1234567Z"),
        Err(Unported)
    );
    assert_eq!(
        parse_creation_time(b"2026-99-99T12:34:56.5Z"),
        Err(Unported)
    );
    // Multi-byte VINTs, leading 0x00, truncated VINT, and EOF.
    let mut r = Reader::new(&[0x41, 0x01, 0x01, 0, 0, 0, 0, 0, 0, 0x05]);
    assert_eq!(r.read_vint(), Ok(0x101));
    assert_eq!(r.read_vint(), Ok(5));
    assert_eq!(r.read_vint(), Err(Unported));
    assert_eq!(Reader::new(&[0x00]).read_vint(), Err(Unported));
    assert_eq!(Reader::new(&[0x40]).read_vint(), Err(Unported));
}

/// WebM video + audio, `V_MS/VFW/FOURCC`, `A_PCM/INT/LIT`, `A_VORBIS`,
/// `A_FLAC`, `A_MS/ACM`, `_STATISTICS_TAGS` `BPS`, attachments, and `DateUTC`
/// / `creation_time`.
#[test]
fn reads_video_audio_codecs_tags_and_attachments() {
    // 1. Matroska with `V_MS/VFW/FOURCC` (XVID) + `A_VORBIS` (nominal bitrate),
    //    `creation_time` nested inside a `SimpleTag`, `DateUTC`, and JPEG cover.
    let mut bmih = vec![0u8; 40];
    bmih[16..20].copy_from_slice(b"XVID");
    let v_nondef = video_track(1, &[1], false, (b"V_VP9", Some(b"VP9"), None), (320, 240));
    let v_def = video_track(
        2,
        &[2],
        true,
        (b"V_MS/VFW/FOURCC", None, Some(&bmih)),
        (640, 480),
    );
    let mut vorbis_priv = vec![2, 30, 10, 1];
    vorbis_priv.extend_from_slice(b"vorbis");
    vorbis_priv.extend_from_slice(&0u32.to_le_bytes());
    vorbis_priv.push(2);
    vorbis_priv.extend_from_slice(&48_000u32.to_le_bytes());
    vorbis_priv.extend_from_slice(&0u32.to_le_bytes());
    vorbis_priv.extend_from_slice(&128_000u32.to_le_bytes());
    vorbis_priv.extend_from_slice(&0u32.to_le_bytes());
    vorbis_priv.extend_from_slice(&[0xb8, 1]);
    let a_vorbis = audio_track(
        3,
        Some(&[3]),
        true,
        (b"A_VORBIS", Some(b"Vorbis"), Some(&vorbis_priv)),
        (48_000.0, 2, None),
    );
    let a_no_uid = audio_track(4, None, true, (b"A_OPUS", None, None), (48_000.0, 2, None));
    let tracks = elem(
        &[0x16, 0x54, 0xae, 0x6b],
        &[
            v_nondef,
            v_def.clone(),
            v_def,
            a_vorbis,
            a_no_uid,
            elem(&[0xec], &[0]),
        ]
        .concat(),
    );
    let nested_ct = simple_tag(b"CREATION_TIME", b"2026-01-15T12:34:56.000000Z", &[]);
    let nested_ct2 = simple_tag(b"CREATION_TIME", b"2027-01-01T00:00:00Z", &[]);
    let nested_bps = simple_tag(b"BPS", b"99999", &[]);
    let nameless_tag = elem(&[0x67, 0xc8], &elem(&[0x45, 0xa3], b"ONLY_NAME"));
    let tags = elem(
        &[0x12, 0x54, 0xc3, 0x67],
        &[
            tag_elem(
                Some(&[2]),
                &[
                    nameless_tag,
                    simple_tag(b"WRAP", b"", &[nested_bps, nested_ct, nested_ct2]),
                ],
            ),
            elem(&[0xec], &[0]),
        ]
        .concat(),
    );
    let jpeg = corpus("small.jpg");
    let att_no_data = elem(&[0x61, 0xa7], &elem(&[0x46, 0x60], b"image/png"));
    let att_empty = elem(
        &[0x61, 0xa7],
        &[elem(&[0x46, 0x60], b"image/png"), elem(&[0x46, 0x5c], b"")].concat(),
    );
    let att_non_img = elem(
        &[0x61, 0xa7],
        &[
            elem(&[0x46, 0x60], b"application/octet-stream"),
            elem(&[0x46, 0x5c], b"bin"),
            elem(&[0x46, 0x6e], b"readme.bin"),
        ]
        .concat(),
    );
    let att_img = elem(
        &[0x61, 0xa7],
        &[
            elem(&[0x46, 0x60], b"image/jpeg"),
            elem(&[0x46, 0x5c], &jpeg),
        ]
        .concat(),
    );
    let att_second = elem(
        &[0x61, 0xa7],
        &[
            elem(&[0x46, 0x60], b"image/png"),
            elem(&[0x46, 0x5c], b"ignored"),
        ]
        .concat(),
    );
    let attachments = elem(
        &[0x19, 0x41, 0xa4, 0x69],
        &[
            att_no_data,
            att_empty,
            att_non_img,
            att_img,
            att_second,
            elem(&[0xec], &[0]),
        ]
        .concat(),
    );
    let seg = elem_unknown(
        &[0x18, 0x53, 0x80, 0x67],
        &[
            info_elem(Some(1_000_000), Some(1000.0), Some(1_000_000_000)),
            tracks,
            tags,
            attachments,
            elem(&[0xec], &[0; 16]),
        ]
        .concat(),
    );
    let file = [ebml_header(b"matroska\0"), seg, elem(&[0xec], &[0])].concat();
    let meta = video(&file).unwrap();
    assert_eq!(lookup(&meta, "fileformat"), Some(&text("matroska")));
    assert_eq!(lookup(&meta, "mime_type"), Some(&text("video/x-matroska")));
    assert_eq!(lookup(&meta, "width"), Some(&Value::Int(640)));
    assert_eq!(lookup(&meta, "height"), Some(&Value::Int(480)));
    assert_eq!(lookup(&meta, "dataformat"), Some(&text("vcm")));
    assert_eq!(
        lookup(&meta, "codec"),
        Some(&text("XviD MPEG-4 (www.xvid.org)"))
    );
    assert_eq!(
        lookup(&meta, "created_timestamp"),
        Some(&Value::Int(1_768_480_496))
    );
    let expected_total = ((file.len() as f64 * 8.0) / 1.0).round() as i64;
    assert_eq!(
        lookup(&meta, "bitrate"),
        Some(&Value::Int(expected_total - 128_000))
    );
    let Some(Value::Array(aud)) = lookup(&meta, "audio") else {
        panic!("expected audio sub-array");
    };
    assert_eq!(lookup(aud, "dataformat"), Some(&text("vorbis")));
    assert_eq!(lookup(aud, "sample_rate"), Some(&Value::Int(48_000)));
    assert_eq!(lookup(aud, "bitrate"), Some(&Value::Int(128_000)));
    assert_eq!(lookup(aud, "channelmode"), Some(&text("stereo")));
    let Some(Value::Array(img)) = lookup(&meta, "image") else {
        panic!("expected JPEG cover");
    };
    assert_eq!(lookup(img, "mime"), Some(&text("image/jpeg")));

    // 2. Audio-only WebM (`A_OPUS`) via `audio()` with `_STATISTICS_TAGS` `BPS`
    //    and `DateUTC` (when no `creation_time` tag).
    let opus_tr = audio_track(
        1,
        Some(&[7]),
        false,
        (b"A_OPUS", None, None),
        (48_000.0, 1, None),
    );
    let tracks_opus = elem(&[0x16, 0x54, 0xae, 0x6b], &opus_tr);
    let tags_bps = elem(
        &[0x12, 0x54, 0xc3, 0x67],
        &tag_elem(Some(&[7]), &[simple_tag(b"BPS", b"64000", &[])]),
    );
    let webm_audio = [
        ebml_header(b"webm"),
        elem(
            &[0x18, 0x53, 0x80, 0x67],
            &[
                info_elem(None, Some(2000.0), Some(2_000_000_000)),
                tracks_opus,
                tags_bps,
            ]
            .concat(),
        ),
    ]
    .concat();
    let meta = audio(&webm_audio).unwrap();
    assert_eq!(lookup(&meta, "dataformat"), Some(&text("A_OPUS")));
    assert_eq!(lookup(&meta, "bitrate"), Some(&Value::Int(64_000)));
    assert_eq!(lookup(&meta, "channelmode"), Some(&text("mono")));
    assert_eq!(lookup(&meta, "fileformat"), Some(&text("webm")));
    assert_eq!(lookup(&meta, "mime_type"), Some(&text("audio/webm")));
    assert_eq!(lookup(&meta, "length"), Some(&Value::Int(2)));
    assert_eq!(
        lookup(&meta, "created_timestamp"),
        Some(&Value::Int(978_307_202))
    );
}

/// `A_FLAC`, `A_PCM/INT/LIT`, `A_MS/ACM`, audio-only bitrate inference,
/// video+audio BPS tags, lacing modes (none, Xiph, fixed, EBML), header
/// early exit, and cluster-based duration fallback when `Duration` is absent.
#[test]
fn reads_flac_pcm_acm_lacing_and_cluster_duration() {
    // 1. `A_FLAC` in Matroska (with cluster block offset so `matroska_flac` runs),
    //    using `ClusterBlockGroup` -> `ClusterBlock` with Xiph lacing (including 255 byte),
    //    EBML lacing, and fixed lacing, plus `MATROSKA_SCAN_HEADER` early exit.
    let mut flac_priv = b"fLaC".to_vec();
    let word = (44_100u64 << 44) | (1u64 << 41) | (15u64 << 36) | 44_100u64;
    let mut si = vec![0u8; 34];
    si[10..18].copy_from_slice(&word.to_be_bytes());
    flac_priv.extend_from_slice(&[0x80, 0, 0, 34]);
    flac_priv.extend_from_slice(&si);
    let flac_tr = audio_track(
        1,
        Some(&[1]),
        true,
        (b"A_FLAC", None, Some(&flac_priv)),
        (8000.0, 1, None),
    );
    let tracks = elem(&[0x16, 0x54, 0xae, 0x6b], &flac_tr);
    let blk_xiph = elem(&[0xa1], &[0x81, 0, 0, 0x02, 1, 255, 1, 0, 0]); // Xiph 2 frames
    let blk_group = elem(&[0xa0], &[blk_xiph, elem(&[0x9b], &[10])].concat());
    let blk_fixed = simple_block(1, 0x04, &[1, 0, 0]); // fixed lacing
    let blk_ebml = simple_block(1, 0x06, &[1, 0x85, 0, 0]); // EBML lacing
    let cl = cluster(0, &[blk_group, blk_fixed, blk_ebml, elem(&[0xec], &[0])]);
    // Put a `Tags` element AFTER `Cluster`: early exit stops before it!
    let ct_tag = simple_tag(b"CREATION_TIME", b"2026-01-15T12:34:56Z", &[]);
    let late_tags = elem(&[0x12, 0x54, 0xc3, 0x67], &tag_elem(None, &[ct_tag]));
    let mkv_flac = [
        ebml_header(b"matroska"),
        elem(
            &[0x18, 0x53, 0x80, 0x67],
            &[info_elem(None, Some(1000.0), None), tracks, cl, late_tags].concat(),
        ),
    ]
    .concat();
    let meta = audio(&mkv_flac).unwrap();
    assert_eq!(lookup(&meta, "dataformat"), Some(&text("flac")));
    assert_eq!(lookup(&meta, "sample_rate"), Some(&Value::Int(44_100)));
    assert_eq!(lookup(&meta, "channels"), Some(&Value::Int(2)));
    assert_eq!(lookup(&meta, "bits_per_sample"), Some(&Value::Int(16)));
    assert_eq!(lookup(&meta, "mime_type"), Some(&text("audio/x-matroska")));
    assert_eq!(lookup(&meta, "created_timestamp"), None); // early exit skipped late_tags!
    assert_eq!(
        lookup(&meta, "bitrate"),
        Some(&Value::Float(Float::from_f64(mkv_flac.len() as f64 * 8.0)))
    );

    // 2. `A_PCM/INT/LIT` and `A_MS/ACM` in audio-only Matroska, plus BPS on existing bitrate.
    let pcm_t1 = audio_track(
        1,
        Some(&[1]),
        true,
        (b"A_PCM/INT/LIT", None, None),
        (16_000.0, 1, Some(16)),
    );
    let pcm_t2 = audio_track(
        2,
        Some(&[2]),
        false,
        (b"A_OPUS", None, None),
        (48_000.0, 1, None),
    );
    let pcm_tracks = elem(
        &[0x16, 0x54, 0xae, 0x6b],
        &[pcm_t1, pcm_t2.clone()].concat(),
    );
    // Track 1 already has a PCM bitrate so its `BPS` tag is ignored; track 2's
    // `BPS` tag is added, and a later `BPS` tag for track 2 wins.
    let pcm_tags = elem(
        &[0x12, 0x54, 0xc3, 0x67],
        &[
            tag_elem(Some(&[1]), &[simple_tag(b"BPS", b"99999", &[])]),
            tag_elem(Some(&[2]), &[simple_tag(b"BPS", b"500", &[])]),
            tag_elem(Some(&[2]), &[simple_tag(b"BPS", b"1000", &[])]),
        ]
        .concat(),
    );
    let mkv_pcm = [
        ebml_header(b"matroska"),
        elem(&[0x18, 0x53, 0x80, 0x67], &[pcm_tracks, pcm_tags].concat()),
    ]
    .concat();
    let meta = audio(&mkv_pcm).unwrap();
    assert_eq!(
        lookup(&meta, "bitrate"),
        Some(&Value::Float(Float::from_f64(256_000.0 + 1000.0)))
    );
    // Duration-less file with nonzero bitrate computes `playtime_seconds` from filesize/bitrate.
    assert_eq!(lookup(&meta, "length_formatted"), Some(&text("0:00")));

    let slow_bps = [
        ebml_header(b"matroska"),
        elem(
            &[0x18, 0x53, 0x80, 0x67],
            &[
                elem(&[0x16, 0x54, 0xae, 0x6b], &pcm_t2),
                elem(
                    &[0x12, 0x54, 0xc3, 0x67],
                    &tag_elem(Some(&[2]), &[simple_tag(b"BPS", b"400", &[])]),
                ),
            ]
            .concat(),
        ),
    ]
    .concat();
    let slow_secs = (slow_bps.len() as f64 * 8.0) / 400.0;
    assert_eq!(
        lookup(&audio(&slow_bps).unwrap(), "length"),
        Some(&Value::Int(slow_secs.round() as i64))
    );

    let mut wf = vec![0u8; 16];
    wf[0..2].copy_from_slice(&1u16.to_le_bytes());
    wf[2..4].copy_from_slice(&1u16.to_le_bytes());
    wf[4..8].copy_from_slice(&8000u32.to_le_bytes());
    wf[8..12].copy_from_slice(&8000u32.to_le_bytes());
    wf[14..16].copy_from_slice(&8u16.to_le_bytes());
    let acm_tr = audio_track(
        1,
        Some(&[1]),
        true,
        (b"A_MS/ACM", None, Some(&wf)),
        (8000.0, 1, None),
    );
    let acm_tracks = elem(&[0x16, 0x54, 0xae, 0x6b], &acm_tr);
    let mkv_acm = [
        ebml_header(b"matroska"),
        elem(&[0x18, 0x53, 0x80, 0x67], &acm_tracks),
    ]
    .concat();
    let meta = audio(&mkv_acm).unwrap();
    assert_eq!(lookup(&meta, "bitrate"), Some(&Value::Int(64_000)));
    assert_eq!(
        lookup(&meta, "codec"),
        Some(&text("Pulse Code Modulation (PCM)"))
    );

    // 3. Missing `Duration` on <= 1 MiB file: estimates playtime from ClusterTimecode
    //    (min=100, max=2100 -> 2.0s), plus video BPS tag and video+audio both unrated.
    let v_only = elem(
        &[0x16, 0x54, 0xae, 0x6b],
        &video_track(1, &[9], true, (b"V_VP8", None, None), (160, 120)),
    );
    let v_bps = elem(
        &[0x12, 0x54, 0xc3, 0x67],
        &tag_elem(Some(&[9]), &[simple_tag(b"BPS", b"50000", &[])]),
    );
    let no_dur = [
        ebml_header(b"webm"),
        elem(
            &[0x18, 0x53, 0x80, 0x67],
            &[
                info_elem(Some(1_000_000), None, None),
                v_only.clone(),
                cluster(100, &[simple_block(1, 0, &[])]),
                cluster(2100, &[simple_block(1, 0, &[0])]),
                v_bps,
            ]
            .concat(),
        ),
    ]
    .concat();
    let meta = video(&no_dur).unwrap();
    assert_eq!(lookup(&meta, "length"), Some(&Value::Int(2)));
    assert_eq!(lookup(&meta, "bitrate"), Some(&Value::Int(50_000)));

    // Video-only WebM with `Duration` and no BPS infers video bitrate from size.
    let v_infer = [
        ebml_header(b"webm"),
        elem(
            &[0x18, 0x53, 0x80, 0x67],
            &[info_elem(None, Some(1000.0), None), v_only.clone()].concat(),
        ),
    ]
    .concat();
    assert_eq!(
        lookup(&video(&v_infer).unwrap(), "bitrate"),
        Some(&Value::Int((v_infer.len() * 8) as i64))
    );

    // Video with `BPS = "abc"` (parses as 0) omits `bitrate`, empty-`CodecID`
    // video with rated audio does not infer video bitrate, video+BPS+rated
    // audio keeps video BPS, and video+rated audio without `Duration` omits it.
    let v_zero_bps = [
        ebml_header(b"webm"),
        elem(
            &[0x18, 0x53, 0x80, 0x67],
            &[
                v_only,
                elem(
                    &[0x12, 0x54, 0xc3, 0x67],
                    &tag_elem(Some(&[9]), &[simple_tag(b"BPS", b"abc", &[])]),
                ),
            ]
            .concat(),
        ),
    ]
    .concat();
    assert_eq!(lookup(&video(&v_zero_bps).unwrap(), "bitrate"), None);

    let rated_a = audio_track(
        2,
        Some(&[2]),
        true,
        (b"A_PCM/INT/LIT", None, None),
        (8000.0, 1, Some(8)),
    );
    let empty_v = video_track(1, &[1], true, (b"", None, None), (160, 120));
    let named_v = video_track(1, &[1], true, (b"V_VP8", None, None), (160, 120));
    let ev_tracks = elem(
        &[0x16, 0x54, 0xae, 0x6b],
        &[empty_v, rated_a.clone()].concat(),
    );
    let ev_file = [
        ebml_header(b"webm"),
        elem(
            &[0x18, 0x53, 0x80, 0x67],
            &[info_elem(None, Some(1000.0), None), ev_tracks].concat(),
        ),
    ]
    .concat();
    assert_eq!(lookup(&video(&ev_file).unwrap(), "bitrate"), None);
    let va_rated = elem(
        &[0x16, 0x54, 0xae, 0x6b],
        &[named_v.clone(), rated_a.clone()].concat(),
    );
    let vbps_a = [
        ebml_header(b"webm"),
        elem(
            &[0x18, 0x53, 0x80, 0x67],
            &[
                info_elem(None, Some(1000.0), None),
                va_rated,
                elem(
                    &[0x12, 0x54, 0xc3, 0x67],
                    &tag_elem(Some(&[1]), &[simple_tag(b"BPS", b"40000", &[])]),
                ),
            ]
            .concat(),
        ),
    ]
    .concat();
    assert_eq!(
        lookup(&video(&vbps_a).unwrap(), "bitrate"),
        Some(&Value::Int(40_000))
    );
    let va_nodur_tr = elem(
        &[0x16, 0x54, 0xae, 0x6b],
        &[named_v.clone(), rated_a].concat(),
    );
    let va_nodur = [
        ebml_header(b"webm"),
        elem(&[0x18, 0x53, 0x80, 0x67], &va_nodur_tr),
    ]
    .concat();
    let va_nodur_meta = video(&va_nodur).unwrap();
    assert_eq!(lookup(&va_nodur_meta, "bitrate"), None);
    assert_eq!(
        lookup(&va_nodur_meta, "length_formatted"),
        Some(&text("0:00"))
    );

    // `CleanUp()` strips empty `dataformat`, `bits_per_sample == 0`, and
    // `bitrate == 0` from `audio`; empty `TrackUID`/`TagTrackUID` ignores `BPS`.
    let clean_a = audio_track(1, Some(b""), true, (b"", None, None), (8000.0, 1, Some(0)));
    let clean_file = [
        ebml_header(b"matroska"),
        elem(
            &[0x18, 0x53, 0x80, 0x67],
            &[
                elem(&[0x16, 0x54, 0xae, 0x6b], &clean_a),
                elem(
                    &[0x12, 0x54, 0xc3, 0x67],
                    &tag_elem(Some(b""), &[simple_tag(b"BPS", b"1000", &[])]),
                ),
            ]
            .concat(),
        ),
    ]
    .concat();
    let clean_meta = audio(&clean_file).unwrap();
    assert_eq!(lookup(&clean_meta, "dataformat"), None);
    assert_eq!(lookup(&clean_meta, "bits_per_sample"), None);
    assert_eq!(lookup(&clean_meta, "bitrate"), None);

    let acm_zero = audio_track(
        1,
        Some(&[1]),
        true,
        (b"A_MS/ACM", None, Some(&[0u8; 16])),
        (8000.0, 1, None),
    );
    let acm_zero_file = [
        ebml_header(b"matroska"),
        elem(
            &[0x18, 0x53, 0x80, 0x67],
            &elem(&[0x16, 0x54, 0xae, 0x6b], &acm_zero),
        ),
    ]
    .concat();
    let acm_zero_meta = audio(&acm_zero_file).unwrap();
    assert_eq!(lookup(&acm_zero_meta, "bitrate"), None);
    assert_eq!(lookup(&acm_zero_meta, "bits_per_sample"), None);

    // Streamless Matroska with `Duration` infers `audio.bitrate` (getID3 sets
    // `audio.dataformat = ''` in `openfile()`).
    let sd = [
        ebml_header(b"matroska"),
        elem(
            &[0x18, 0x53, 0x80, 0x67],
            &info_elem(None, Some(1000.0), None),
        ),
    ]
    .concat();
    let sd_meta = audio(&sd).unwrap();
    assert_eq!(
        lookup(&sd_meta, "bitrate"),
        Some(&Value::Float(Float::from_f64(sd.len() as f64 * 8.0)))
    );

    // Video + empty-`CodecID` audio with `Duration` infers video bitrate.
    let v_empty_a = [
        ebml_header(b"webm"),
        elem(
            &[0x18, 0x53, 0x80, 0x67],
            &[
                info_elem(None, Some(1000.0), None),
                elem(
                    &[0x16, 0x54, 0xae, 0x6b],
                    &[
                        video_track(1, &[1], true, (b"V_VP8", None, None), (160, 120)),
                        audio_track(2, Some(&[2]), true, (b"", None, None), (8000.0, 1, None)),
                    ]
                    .concat(),
                ),
            ]
            .concat(),
        ),
    ]
    .concat();
    assert_eq!(
        lookup(&video(&v_empty_a).unwrap(), "bitrate"),
        Some(&Value::Int((v_empty_a.len() * 8) as i64))
    );

    // Zero channels or zero sample rate omits `compression_ratio`.
    for (rate, ch) in [(0.0f32, 1u8), (8000.0, 0)] {
        let a_tr = audio_track(
            1,
            Some(&[1]),
            true,
            (b"A_OPUS", None, None),
            (rate, ch, None),
        );
        let f = [
            ebml_header(b"webm"),
            elem(
                &[0x18, 0x53, 0x80, 0x67],
                &[
                    info_elem(None, Some(1000.0), None),
                    elem(&[0x16, 0x54, 0xae, 0x6b], &a_tr),
                ]
                .concat(),
            ),
        ]
        .concat();
        assert_eq!(lookup(&audio(&f).unwrap(), "compression_ratio"), None);
    }

    // Empty `Cluster` before `Tracks` does not early-exit, and 2 tracks across
    // 2 clusters waits until both tracks have a block.
    let opus2 = audio_track(
        2,
        Some(&[2]),
        true,
        (b"A_OPUS", None, None),
        (48_000.0, 1, None),
    );
    let cl_tracks = elem(
        &[0x16, 0x54, 0xae, 0x6b],
        &[named_v, opus2.clone()].concat(),
    );
    let ct_mid = simple_tag(b"CREATION_TIME", b"2026-01-15T12:34:56Z", &[]);
    let cl_before = [
        ebml_header(b"webm"),
        elem(
            &[0x18, 0x53, 0x80, 0x67],
            &[
                info_elem(None, Some(1000.0), None),
                cluster(0, &[]),
                cl_tracks,
                cluster(0, &[simple_block(1, 0, &[0])]),
                elem(&[0x12, 0x54, 0xc3, 0x67], &tag_elem(None, &[ct_mid])),
                cluster(500, &[simple_block(2, 0, &[0])]),
            ]
            .concat(),
        ),
    ]
    .concat();
    assert_eq!(
        lookup(&video(&cl_before).unwrap(), "created_timestamp"),
        Some(&Value::Int(1_768_480_496))
    );

    // Video + Audio without bitrates leaves both bitrates unset, and streamless
    // Matroska omits `mime_type`.
    let other_tr = elem(
        &[0xae],
        &[elem(&[0x73, 0xc5], &[3]), elem(&[0x83], &[3])].concat(),
    );
    let va_tracks = elem(
        &[0x16, 0x54, 0xae, 0x6b],
        &[
            video_track(1, &[1], true, (b"V_VP8", None, None), (160, 120)),
            opus2,
            other_tr,
        ]
        .concat(),
    );
    let va_file = [
        ebml_header(b"webm"),
        elem(
            &[0x18, 0x53, 0x80, 0x67],
            &[info_elem(None, Some(1000.0), None), va_tracks].concat(),
        ),
    ]
    .concat();
    assert_eq!(lookup(&video(&va_file).unwrap(), "bitrate"), None);

    let streamless = [
        ebml_header(b"matroska"),
        elem(&[0x18, 0x53, 0x80, 0x67], &[]),
    ]
    .concat();
    let v_meta = video(&streamless).unwrap();
    assert_eq!(lookup(&v_meta, "mime_type"), None);
    assert_eq!(lookup(&v_meta, "fileformat"), Some(&text("matroska")));
    assert_eq!(lookup(&audio(&streamless).unwrap(), "mime_type"), None);
}

/// Refuses unknown doctypes, unported audio codecs with offsets, missing PCM
/// bit depth, >1 MiB files without `Duration`, unsupported cover MIME,
/// deep `SimpleTag` nesting and malformed blocks.
#[test]
fn refuses_unported_and_hostile_matroska() {
    assert_eq!(video(&ebml_header(b"other")), Err(Unported));
    assert_eq!(video(&elem(&[0x1a, 0x45, 0xdf, 0xa3], &[])), Err(Unported));
    // Unported audio codec (`A_AC3`) with block offset -> `Unported`, without -> `Ok`.
    let ac3_tr = audio_track(
        1,
        Some(&[1]),
        true,
        (b"A_AC3", None, None),
        (48_000.0, 2, None),
    );
    let ac3_track = elem(&[0x16, 0x54, 0xae, 0x6b], &ac3_tr);
    let ac3_no_blk = [
        ebml_header(b"matroska"),
        elem(&[0x18, 0x53, 0x80, 0x67], &ac3_track),
    ]
    .concat();
    assert!(audio(&ac3_no_blk).is_ok());
    let ac3_with_blk = [
        ebml_header(b"matroska"),
        elem(
            &[0x18, 0x53, 0x80, 0x67],
            &[ac3_track, cluster(0, &[simple_block(1, 0, &[0])])].concat(),
        ),
    ]
    .concat();
    assert_eq!(audio(&ac3_with_blk), Err(Unported));

    // `A_PCM/INT/BIG` without `BitDepth` -> `Unported`.
    let pcm_tr = audio_track(
        1,
        Some(&[1]),
        true,
        (b"A_PCM/INT/BIG", None, None),
        (8000.0, 1, None),
    );
    let pcm_nobits = [
        ebml_header(b"matroska"),
        elem(
            &[0x18, 0x53, 0x80, 0x67],
            &elem(&[0x16, 0x54, 0xae, 0x6b], &pcm_tr),
        ),
    ]
    .concat();
    assert_eq!(audio(&pcm_nobits), Err(Unported));

    // `> 1 MiB` without `Duration` -> `Unported`.
    let big_no_dur = [
        ebml_header(b"webm"),
        elem_unknown(
            &[0x18, 0x53, 0x80, 0x67],
            &[
                cluster(0, &[simple_block(1, 0, &[0])]),
                vec![0u8; CLUSTER_SCAN_LIMIT],
            ]
            .concat(),
        ),
    ]
    .concat();
    assert_eq!(video(&big_no_dur), Err(Unported));

    // Unsupported attachment image MIME (`image/bmp`) -> `Unported`.
    let bad_att = elem(
        &[0x19, 0x41, 0xa4, 0x69],
        &elem(
            &[0x61, 0xa7],
            &[
                elem(&[0x46, 0x60], b"image/bmp"),
                elem(&[0x46, 0x5c], b"BM"),
            ]
            .concat(),
        ),
    );
    let mkv_bad_att = [
        ebml_header(b"matroska"),
        elem(&[0x18, 0x53, 0x80, 0x67], &bad_att),
    ]
    .concat();
    assert_eq!(video(&mkv_bad_att), Err(Unported));
    assert_eq!(audio(&mkv_bad_att), Err(Unported));

    // Block whose header overruns `end` (with trailing bytes so `b.get` succeeds
    // and `self.at > end` triggers) -> `Unported`.
    let bad_blk = elem(&[0xa3], &[0x81, 0, 0, 0x04]);
    let mkv_bad_blk = [
        ebml_header(b"webm"),
        elem(
            &[0x18, 0x53, 0x80, 0x67],
            &cluster(0, &[bad_blk, elem(&[0xec], &[0; 8])]),
        ),
    ]
    .concat();
    assert_eq!(video(&mkv_bad_blk), Err(Unported));

    // Exact boundary tests for `MAX_DEPTH` and `CLUSTER_SCAN_LIMIT`, plus zero-dimension/empty-codec video, empty tags,
    // `A_VORBIS` without nominal bitrate, and `A_FLAC` without block offset.
    let mut ok_nested = simple_tag(b"CREATION_TIME", b"2026-01-15T12:34:56Z", &[]);
    for _ in 0..MAX_DEPTH {
        ok_nested = simple_tag(b"A", b"B", &[ok_nested]);
    }
    let ok_deep_tag = tag_elem(None, &[ok_nested.clone()]);
    let ok_deep = [
        ebml_header(b"matroska"),
        elem(
            &[0x18, 0x53, 0x80, 0x67],
            &elem(&[0x12, 0x54, 0xc3, 0x67], &ok_deep_tag),
        ),
    ]
    .concat();
    assert_eq!(
        lookup(&video(&ok_deep).unwrap(), "created_timestamp"),
        Some(&Value::Int(1_768_480_496))
    );
    let too_deep = [
        ebml_header(b"matroska"),
        elem(
            &[0x18, 0x53, 0x80, 0x67],
            &elem(
                &[0x12, 0x54, 0xc3, 0x67],
                &tag_elem(None, &[simple_tag(b"A", b"B", &[ok_nested])]),
            ),
        ),
    ]
    .concat();
    assert_eq!(video(&too_deep), Err(Unported));

    // `CLUSTER_SCAN_LIMIT` exact boundary: `len == CLUSTER_SCAN_LIMIT` passes,
    // `len == CLUSTER_SCAN_LIMIT + 1` fails.
    let base_no_dur = [
        ebml_header(b"webm"),
        elem_unknown(
            &[0x18, 0x53, 0x80, 0x67],
            &cluster(0, &[simple_block(1, 0, &[0])]),
        ),
    ]
    .concat();
    let pad_len = CLUSTER_SCAN_LIMIT - base_no_dur.len() - 4;
    let at_limit = [base_no_dur.clone(), elem(&[0xec], &vec![0u8; pad_len])].concat();
    assert_eq!(at_limit.len(), CLUSTER_SCAN_LIMIT);
    assert!(video(&at_limit).is_ok());
    let over_limit = [base_no_dur, elem(&[0xec], &vec![0u8; pad_len + 1])].concat();
    assert_eq!(over_limit.len(), CLUSTER_SCAN_LIMIT + 1);
    assert_eq!(video(&over_limit), Err(Unported));

    // Video track with 0x0 size, empty `CodecID`, empty `CodecName`, and
    // `A_VORBIS` without `"vorbis"` + `A_FLAC` without block offset.
    let zero_v = video_track(1, &[1], true, (b"", Some(b""), None), (0, 0));
    let vorb_bad = audio_track(
        2,
        Some(&[2]),
        true,
        (b"A_VORBIS", None, Some(b"nope")),
        (8000.0, 1, None),
    );
    let flac_no_off = audio_track(
        3,
        Some(&[3]),
        false,
        (b"A_FLAC", None, Some(b"fLaC")),
        (8000.0, 1, None),
    );
    let empty_tags = elem(
        &[0x12, 0x54, 0xc3, 0x67],
        &tag_elem(
            Some(&[2]),
            &[
                simple_tag(b"BPS", b"", &[]),
                simple_tag(b"CREATION_TIME", b"", &[]),
                simple_tag(b"CREATION_TIME", b"2026-01-15T12:34:56Z", &[]),
                simple_tag(b"CREATION_TIME", b"2027-01-01T00:00:00Z", &[]),
            ],
        ),
    );
    let edge_tr = elem(
        &[0x16, 0x54, 0xae, 0x6b],
        &[zero_v, vorb_bad, flac_no_off].concat(),
    );
    let edge_mkv = [
        ebml_header(b"matroska"),
        elem(&[0x18, 0x53, 0x80, 0x67], &[edge_tr, empty_tags].concat()),
    ]
    .concat();
    let meta = video(&edge_mkv).unwrap();
    assert_eq!(lookup(&meta, "width"), None);
    assert_eq!(lookup(&meta, "height"), None);
    assert_eq!(lookup(&meta, "dataformat"), None);
    assert_eq!(lookup(&meta, "codec"), None);
    assert_eq!(
        lookup(&meta, "created_timestamp"),
        Some(&Value::Int(1_768_480_496))
    );

    // An element of no known end, as a live stream writes them.
    const UNK_SEG: &[u8] = &[
        0x18, 0x53, 0x80, 0x67, 0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    ];

    // Truncated/corrupt EBML elements covering every reader error path and
    // codec/creation_time error propagation in `analyze()`.
    let hdr = ebml_header(b"matroska");
    let seg = |inner: &[u8]| [hdr.as_slice(), UNK_SEG, inner].concat();
    let tr = |b: &[u8]| seg(&elem(&[0x16, 0x54, 0xae, 0x6b], b));
    let te = |b: &[u8]| tr(&elem(&[0xae], b));
    let tg = |b: &[u8]| seg(&elem(&[0x12, 0x54, 0xc3, 0x67], b));
    let tag = |b: &[u8]| tg(&elem(&[0x73, 0x73], b));
    let att = |b: &[u8]| seg(&elem(&[0x19, 0x41, 0xa4, 0x69], b));
    let cl = |b: &[u8]| seg(&elem(&[0x1f, 0x43, 0xb6, 0x75], b));
    let bad_vorb = audio_track(
        1,
        Some(&[1]),
        true,
        (b"A_VORBIS", None, Some(b"\x01vorbisshort")),
        (48_000.0, 2, None),
    );
    let bad_flac = audio_track(
        1,
        Some(&[1]),
        true,
        (b"A_FLAC", None, Some(b"nope")),
        (48_000.0, 2, None),
    );
    let bad_ct = tag_elem(None, &[simple_tag(b"CREATION_TIME", b"bad-date", &[])]);
    let nine_zeros = [0xd7, 0x89, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let bad_date = [0x44, 0x61, 0x89, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let trunc_cases: Vec<Vec<u8>> = vec![
        vec![0x00],
        vec![0x1a, 0x45, 0xdf, 0xa3],
        vec![0x1a, 0x45, 0xdf, 0xa3, 0x82, 0x00, 0x00],
        vec![0x1a, 0x45, 0xdf, 0xa3, 0x84, 0x42, 0x82, 0x8a, b'w'],
        seg(&[0x00]),
        // `Info` errors
        seg(&[0x15, 0x49, 0xa9, 0x66, 0x82, 0x00, 0x00]),
        seg(&elem(
            &[0x15, 0x49, 0xa9, 0x66],
            &[0x2a, 0xd7, 0xb1, 0x8a, 1],
        )),
        seg(&elem(&[0x15, 0x49, 0xa9, 0x66], &[0x44, 0x89, 0x82, 1, 2])),
        seg(&elem(&[0x15, 0x49, 0xa9, 0x66], &bad_date)),
        // `Tracks` / `TrackEntry` / `Video` / `Audio` errors
        seg(&[0x16, 0x54, 0xae, 0x6b, 0x82, 0x00, 0x00]),
        tr(&[0xae, 0x82, 0x00, 0x00]),
        te(&nine_zeros),
        te(&[0x73, 0xc5, 0x8a, 1]),
        te(&[0x83, 0x8a, 1]),
        te(&[0x88, 0x8a, 1]),
        te(&[0x86, 0x8a, 1]),
        te(&[0x25, 0x86, 0x88, 0x8a, 1]),
        te(&[0x63, 0xa2, 0x8a, 1]),
        te(&[0x22, 0xb5, 0x9c, 0x8a, 1]),
        te(&[0xe0, 0x82, 0x00, 0x00]),
        te(&elem(&[0xe0], &[0xb0, 0x8a, 1])),
        te(&elem(&[0xe0], &[0xba, 0x8a, 1])),
        te(&[0xe1, 0x82, 0x00, 0x00]),
        te(&elem(&[0xe1], &[0xb5, 0x82, 1, 2])),
        te(&elem(&[0xe1], &[0x9f, 0x8a, 1])),
        te(&elem(&[0xe1], &[0x62, 0x64, 0x8a, 1])),
        // `Tags` / `Tag` / `Targets` / `SimpleTag` errors
        seg(&[0x12, 0x54, 0xc3, 0x67, 0x82, 0x00, 0x00]),
        tg(&[0x73, 0x73, 0x82, 0x00, 0x00]),
        tag(&[0x63, 0xc0, 0x82, 0x00, 0x00]),
        tag(&elem(&[0x63, 0xc0], &[0x63, 0xc5, 0x8a, 1])),
        tag(&[0x67, 0xc8, 0x82, 0x00, 0x00]),
        tag(&elem(&[0x67, 0xc8], &[0x45, 0xa3, 0x8a, 1])),
        tag(&elem(&[0x67, 0xc8], &[0x44, 0x87, 0x8a, 1])),
        // `Attachments` / `AttachedFile` errors
        seg(&[0x19, 0x41, 0xa4, 0x69, 0x82, 0x00, 0x00]),
        att(&[0x61, 0xa7, 0x82, 0x00, 0x00]),
        att(&elem(&[0x61, 0xa7], &[0x46, 0x60, 0x8a, 1])),
        att(&elem(&[0x61, 0xa7], &[0x46, 0x5c, 0x8a, 1])),
        // `Cluster` / `BlockGroup` / `Block` / `SimpleBlock` errors
        seg(&[0x1f, 0x43, 0xb6, 0x75, 0x82, 0x00, 0x00]),
        cl(&[0xe7, 0x8a, 1]),
        cl(&[0xa0, 0x82, 0x00, 0x00]),
        cl(&elem(&[0xa0], &[0xa1, 0x81, 0x00])),
        cl(&[0xa3, 0x81, 0x00]),
        cl(&[0xa3, 0x82, 0x81, 0x00]),
        cl(&[0xa3, 0x84, 0x81, 0, 0, 0x02]),
        cl(&[0xa3, 0x85, 0x81, 0, 0, 0x06, 1]),
        cl(&[0xa3, 0x85, 0x81, 0, 0, 0x02, 1]),
        // `A_VORBIS` short header, `A_FLAC` bad private with offset, bad `CREATION_TIME`
        tr(&bad_vorb),
        seg(&[
            elem(&[0x16, 0x54, 0xae, 0x6b], &bad_flac),
            cluster(0, &[simple_block(1, 0, &[0])]),
        ]
        .concat()),
        tg(&bad_ct),
    ];
    for (idx, bad) in trunc_cases.iter().enumerate() {
        assert_eq!(video(bad), Err(Unported), "trunc case {idx}");
    }
}

/// `body` in a Matroska segment.
fn mkv(body: &[Vec<u8>]) -> Vec<u8> {
    let segment = elem(&[0x18, 0x53, 0x80, 0x67], &body.concat());
    [ebml_header(b"matroska"), segment].concat()
}

fn tracks(body: &[Vec<u8>]) -> Vec<u8> {
    elem(&[0x16, 0x54, 0xae, 0x6b], &body.concat())
}

fn tags(body: &[Vec<u8>]) -> Vec<u8> {
    elem(&[0x12, 0x54, 0xc3, 0x67], &body.concat())
}

fn opus(num: u8, uid: &[u8]) -> Vec<u8> {
    let codec: (&[u8], _, _) = (b"A_OPUS", None, None);
    audio_track(num, Some(uid), true, codec, (48_000.0, 1, None))
}

fn bitrate(file: &[u8]) -> Option<Value> {
    lookup(&audio(file).unwrap(), "bitrate").cloned()
}

/// PHP's arrays where an element comes twice: the last tracks and the last
/// targets count, and two of the others are left.
#[test]
fn reads_repeated_elements_as_php_keeps_them() {
    let info = info_elem(None, Some(1000.0), None);
    let two = mkv(&[info.clone(), tracks(&[opus(1, &[1])]), tracks(&[])]);
    assert_eq!(lookup(&audio(&two).unwrap(), "mime_type"), None);
    assert_eq!(audio(&mkv(&[info.clone(), info.clone()])), Err(Unported));
    let one = mkv(std::slice::from_ref(&info));
    let headers = [ebml_header(b"matroska"), one.clone()].concat();
    assert_eq!(audio(&headers), Err(Unported));

    // The tag's second targets take the first's place.
    let targets = |uid: &[u8]| elem(&[0x63, 0xc0], &elem(&[0x63, 0xc5], uid));
    let bps = simple_tag(b"BPS", b"700", &[]);
    let tag = |parts: &[Vec<u8>]| tags(&[elem(&[0x73, 0x73], &parts.concat())]);
    let rated = |tag| bitrate(&mkv(&[tracks(&[opus(1, &[1])]), tag]));
    assert_eq!(
        rated(tag(&[targets(&[1]), bps.clone()])),
        Some(Value::Int(700))
    );
    let moved = tag(&[targets(&[1]), targets(&[2]), bps.clone()]);
    assert_eq!(rated(moved), None);
    // The last `Tags` alone.
    let first = tag(&[targets(&[1]), bps]);
    assert_eq!(rated([first, tags(&[])].concat()), None);

    // A stream of a `TrackUID` seen before takes the place of that one.
    let pair = mkv(&[tracks(&[opus(1, &[1]), opus(2, &[1])])]);
    assert_eq!(
        lookup(&audio(&pair).unwrap(), "channels"),
        Some(&Value::Int(1))
    );
}

/// What PHP stops at, or works out as a number not matched here.
#[test]
fn refuses_what_php_cannot_count() {
    let info = |scale, duration| info_elem(scale, duration, None);
    let none = cluster(0, &[]);
    let late = cluster(1000, &[]);
    let tracked = tracks(&[opus(1, &[1])]);
    let long = Some(1000.0);
    // PHP counts the blocks once the info and a track are read.
    for (parts, read) in [
        (vec![info(None, long), tracked.clone(), none.clone()], false),
        (vec![info(None, None), tracked.clone(), none.clone()], false),
        (vec![info(None, long), none.clone()], true),
        (vec![tracked.clone(), none.clone()], true),
    ] {
        assert_eq!(audio(&mkv(&parts)).is_ok(), read);
    }
    // A unit of whole seconds makes PHP's length an integer.
    let timed = |scale| audio(&mkv(&[info(Some(scale), None), none.clone(), late.clone()]));
    assert_eq!(timed(1_000_000_000), Err(Unported));
    let meta = timed(1_000_000).unwrap();
    assert_eq!(lookup(&meta, "length"), Some(&Value::Int(1)));
    let meta = audio(&mkv(&[info(Some(1_000_000_000), Some(3.0))])).unwrap();
    assert_eq!(lookup(&meta, "length"), Some(&Value::Int(3)));

    let zero = audio(&mkv(&[info(None, Some(0.0)), none.clone(), late])).unwrap();
    assert_eq!(lookup(&zero, "length"), None);
    assert_eq!(audio(&mkv(&[info(None, Some(-1.0))])), Err(Unported));
    // A length, or a bitrate, past the integers a float holds.
    let of = |seconds: f32| [info(Some(1_000_000_000), Some(seconds))].to_vec();
    assert!(audio(&mkv(&of(2f32.powi(53)))).is_ok());
    assert_eq!(audio(&mkv(&of(2f32.powi(54)))), Err(Unported));
    let vp8: (&[u8], _, _) = (b"V_VP8", None, None);
    let mut short = of(1e-30);
    short.push(tracks(&[video_track(1, &[1], true, vp8, (16, 16))]));
    assert_eq!(video(&mkv(&short)), Err(Unported));

    let stated = |bps: &str| {
        let tag = tag_elem(Some(&[1]), &[simple_tag(b"BPS", bps.as_bytes(), &[])]);
        audio(&mkv(&[tracked.clone(), tags(&[tag])]))
    };
    assert!(stated("1099511627776").is_ok());
    assert_eq!(stated("1099511627777"), Err(Unported));
    assert_eq!(stated("-1"), Err(Unported));

    // Codec data PHP cannot read, or reads as `false`.
    for (codec, private) in [
        (&b"A_VORBIS"[..], Some(&b""[..])),
        (b"A_MS/ACM", Some(&[1; 15])),
        (b"A_MS/ACM", None),
    ] {
        let track = audio_track(
            1,
            Some(&[1]),
            true,
            (codec, None, private),
            (8000.0, 1, None),
        );
        assert_eq!(audio(&mkv(&[tracks(&[track])])), Err(Unported), "{codec:?}");
    }
    let fourcc: (&[u8], _, Option<&[u8]>) = (b"V_MS/VFW/FOURCC", None, Some(&[0; 19]));
    let track = video_track(1, &[1], true, fourcc, (16, 16));
    assert_eq!(video(&mkv(&[tracks(&[track])])), Err(Unported));

    // A tag's text in the picture's place, at any depth.
    for (value, read) in [(&b"text"[..], false), (b"", true)] {
        let named = simple_tag(b"Picture ", value, &[]);
        let nested = simple_tag(b"A", b"B", &[named]);
        let file = mkv(&[tags(&[tag_elem(None, &[nested])])]);
        assert_eq!(audio(&file).is_ok(), read);
    }
}

/// Elements passed over whose children PHP reads must hold them whole.
#[test]
fn passes_over_masters_php_reads() {
    let seek = |body: &[u8]| elem(&[0x11, 0x4d, 0x9b, 0x74], body);
    let entry = elem(&[0x4d, 0xbb], &elem(&[0x53, 0xab], b"\x16\x54\xae\x6b"));
    assert!(audio(&mkv(&[seek(&entry)])).is_ok());
    assert_eq!(audio(&mkv(&[seek(&[0xec, 0x82, 0])])), Err(Unported));
    assert_eq!(audio(&mkv(&[seek(&[0])])), Err(Unported));
    let inner = seek(&elem(&[0x4d, 0xbb], &[0]));
    assert_eq!(audio(&mkv(&[inner])), Err(Unported));
    // Elsewhere: in the info, a track and a cluster.
    let bad_info = elem(&[0x15, 0x49, 0xa9, 0x66], &elem(&[0x69, 0x24], &[0]));
    let bad_track = tracks(&[elem(&[0xae], &elem(&[0x6d, 0x80], &[0]))]);
    let bad_cluster = cluster(0, &[elem(&[0x58, 0x54], &[0])]);
    for bad in [bad_info, bad_track, bad_cluster] {
        assert_eq!(audio(&mkv(&[bad])), Err(Unported));
    }
    let mut chapters = elem(&[0xb6], &[]);
    for _ in 0..MAX_DEPTH {
        chapters = elem(&[0xb6], &chapters);
    }
    assert!(audio(&mkv(&[chapters.clone()])).is_ok());
    assert_eq!(audio(&mkv(&[elem(&[0xb6], &chapters)])), Err(Unported));
}

/// The tracks and the tags kept, and a track's id, have limits; the blocks
/// do not.
#[test]
fn limits_what_it_keeps() {
    let track = elem(&[0xae], &[]);
    let tag = elem(&[0x73, 0x73], &[]);
    for (count, read) in [(MAX_KEPT, true), (MAX_KEPT + 1, false)] {
        let kept = [
            tracks(&vec![track.clone(); count]),
            tags(&vec![tag.clone(); count]),
        ];
        for list in kept {
            assert_eq!(audio(&mkv(&[list])).is_ok(), read, "{count}");
        }
    }
    assert!(audio(&mkv(&[tracks(&[opus(1, &[1; 8])])])).is_ok());
    assert_eq!(audio(&mkv(&[tracks(&[opus(1, &[1; 9])])])), Err(Unported));

    // A block of a group ends with it, whatever its own size says.
    let over = elem(&[0xa0], &[0xa1, 0x86, 0x81, 0, 0, 0]);
    let info = info_elem(None, Some(1000.0), None);
    let blocks = cluster(0, &[over, simple_block(1, 0, &[0])]);
    let grouped = mkv(&[info, tracks(&[opus(1, &[1]), opus(2, &[2])]), blocks]);
    assert!(audio(&grouped).is_ok());
}

/// The codecs of getID3's other readers are left only once a block of them
/// is there to read, and a video's stated bitrate is its own.
#[test]
fn leaves_other_codecs_and_reads_stated_video_bitrates() {
    let info = info_elem(None, Some(1000.0), None);
    for codec in [
        &b"A_AC3"[..],
        b"A_EAC3",
        b"A_DTS",
        b"A_MPEG/L3",
        b"A_MPEG/L2",
    ] {
        let track = audio_track(
            1,
            Some(&[1]),
            true,
            (codec, None, None),
            (48_000.0, 2, None),
        );
        let tracks = tracks(&[track]);
        let unread = mkv(&[info.clone(), tracks.clone()]);
        assert!(audio(&unread).is_ok(), "{codec:?}");
        let block = cluster(0, &[simple_block(1, 0, &[0])]);
        let read = mkv(&[info.clone(), tracks, block]);
        assert_eq!(audio(&read), Err(Unported), "{codec:?}");
    }

    // So is a FLAC header, here a broken one.
    let flac = (&b"A_FLAC"[..], None, Some(&b"xxxx"[..]));
    let flac = tracks(&[audio_track(1, Some(&[1]), true, flac, (48_000.0, 2, None))]);
    let block = cluster(0, &[simple_block(1, 0, &[0])]);
    assert!(audio(&mkv(&[info.clone(), flac.clone()])).is_ok());
    assert_eq!(audio(&mkv(&[info.clone(), flac, block])), Err(Unported));

    let vp8: (&[u8], _, _) = (b"V_VP8", None, None);
    let track = video_track(1, &[1], true, vp8, (16, 16));
    let stated = tag_elem(Some(&[1]), &[simple_tag(b"BPS", b"5000", &[])]);
    let file = mkv(&[info, tracks(&[track]), tags(&[stated])]);
    let meta = video(&file).unwrap();
    assert_eq!(lookup(&meta, "bitrate"), Some(&Value::Int(5000)));
    let vp8: (&[u8], _, _) = (b"V_VP8", None, None);
    let track = video_track(1, &[1], true, vp8, (16, 16));
    let stated = tag_elem(Some(&[1]), &[simple_tag(b"BPS", b"-1", &[])]);
    let file = mkv(&[tracks(&[track]), tags(&[stated])]);
    assert_eq!(video(&file), Err(Unported));

    // A length the file ends in, and a Vorbis header without a name or a rate.
    let cut = [
        ebml_header(b"matroska"),
        elem(&[0x18, 0x53, 0x80, 0x67], &[]),
        elem(&[0x15, 0x49, 0xa9, 0x66], &[]),
    ]
    .concat();
    assert!(audio(&cut).is_ok());
    let mut cut = mkv(&[info_elem(None, Some(1000.0), None)]);
    cut.truncate(cut.len() - 2);
    assert_eq!(audio(&cut), Err(Unported));
    let mut unrated = [&b"\x01vorbis\0\0\0\0\x01\x40\x1f\0\0"[..], &[0; 14]].concat();
    unrated.extend([0xb8, 1]);
    for (private, read) in [
        (&b"nothing"[..], true),
        (b"\x01vorbis", false),
        (&unrated, true),
    ] {
        let codec = (&b"A_VORBIS"[..], None, Some(private));
        let track = audio_track(1, Some(&[1]), true, codec, (48_000.0, 2, None));
        assert_eq!(audio(&mkv(&[tracks(&[track])])).is_ok(), read);
    }
}
