// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{Value, base64_encode, lookup};

use super::*;

fn ogg_page(flags: u8, granule: u64, seqno: u32, segments: &[u8], body: &[u8]) -> Vec<u8> {
    let mut out = b"OggS".to_vec();
    out.push(0); // version
    out.push(flags);
    out.extend_from_slice(&granule.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes()); // serial
    out.extend_from_slice(&seqno.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // crc
    out.push(u8::try_from(segments.len()).unwrap());
    out.extend_from_slice(segments);
    out.extend_from_slice(body);
    out
}

fn single_packet_page(flags: u8, granule: u64, seqno: u32, packet: &[u8]) -> Vec<u8> {
    let mut segs = Vec::new();
    let mut left = packet.len();
    while left >= 255 {
        segs.push(255);
        left -= 255;
    }
    segs.push(left as u8);
    ogg_page(flags, granule, seqno, &segs, packet)
}

fn vorbis_id(channels: u8, rate: u32, max_br: u32, nom_br: u32, min_br: u32) -> Vec<u8> {
    let mut out = vec![1];
    out.extend_from_slice(b"vorbis");
    out.extend_from_slice(&0u32.to_le_bytes());
    out.push(channels);
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&max_br.to_le_bytes());
    out.extend_from_slice(&nom_br.to_le_bytes());
    out.extend_from_slice(&min_br.to_le_bytes());
    out.push(0xb8);
    out.push(1);
    out
}

fn opus_head(version: u8, channels: u8, input_rate: u32) -> Vec<u8> {
    let mut out = b"OpusHead".to_vec();
    out.push(version);
    out.push(channels);
    out.extend_from_slice(&312u16.to_le_bytes());
    out.extend_from_slice(&input_rate.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.push(0);
    out
}

fn comment_packet(prefix: &[u8], vendor: &[u8], comments: &[&[u8]]) -> Vec<u8> {
    let mut out = prefix.to_vec();
    out.extend_from_slice(&u32::try_from(vendor.len()).unwrap().to_le_bytes());
    out.extend_from_slice(vendor);
    out.extend_from_slice(&u32::try_from(comments.len()).unwrap().to_le_bytes());
    for c in comments {
        out.extend_from_slice(&u32::try_from(c.len()).unwrap().to_le_bytes());
        out.extend_from_slice(c);
    }
    out.push(1);
    out
}

fn picture_block(mime: &[u8], data: &[u8]) -> Vec<u8> {
    let mut out = 3u32.to_be_bytes().to_vec();
    out.extend_from_slice(&u32::try_from(mime.len()).unwrap().to_be_bytes());
    out.extend_from_slice(mime);
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&[0u8; 16]);
    out.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
    out.extend_from_slice(data);
    out
}

/// Quality lookup tiers and `Xiph.Org` matching.
#[test]
fn computes_quality_tiers_and_xiph_vendor() {
    let quality_from_nominal = |nominal| quality(nominal).unwrap();
    assert_eq!(quality_from_nominal(0), "-q -4");
    assert_eq!(quality_from_nominal(56_000), "-q -0.5");
    assert_eq!(quality_from_nominal(48_000), "-q -1");
    assert_eq!(quality_from_nominal(112_000), "-q 3");
    assert_eq!(quality_from_nominal(128_000), "-q 4");
    assert_eq!(quality_from_nominal(160_000), "-q 5");
    assert_eq!(quality_from_nominal(288_000), "-q 8.5");
    assert_eq!(quality_from_nominal(320_000), "-q 9");
    assert_eq!(quality_from_nominal(500_000), "-q 10");
    assert_eq!(quality_from_nominal(255_999), "-q 8");
    assert_eq!(quality_from_nominal(256_000), "-q 8");
    assert_eq!(quality_from_nominal(270_000), "-q 8.2");
    assert_eq!(quality_from_nominal(319_000), "-q 9");
    // PHP prints the sign of a rounded zero.
    assert_eq!(quality_from_nominal(63_900), "-q -0");
    assert_eq!(quality_from_nominal(64_100), "-q 0");
    // Halfway between 0 and 0.1, and between 8.2 and 8.3.
    assert_eq!(quality(64_800), Err(Unported));
    assert_eq!(quality(272_000), Err(Unported));

    let rates = Bitrates {
        max: Some(0),
        nominal: Some(160_000),
        min: Some(0),
    };
    let nominal = "Nominal bitrate: 160kbps";
    for (encoder, channels, rate, options) in [
        (&b"Xiph.Org libVorbis I"[..], 2, 44_100, "-q 5"),
        (b"XiphXOrg", 2, 48_000, "-q 5"),
        (b"Xiph\nOrg", 2, 44_100, nominal),
        (b"Lavf", 2, 44_100, nominal),
        (b"Xiph.Org", 1, 44_100, nominal),
        (b"Xiph.Org", 2, 44_099, nominal),
        (b"Xiph.Org", 2, 48_001, nominal),
    ] {
        assert_eq!(
            vorbis_options(encoder, &rates, channels, rate),
            Ok(Some(options.into())),
            "{encoder:?} {channels} {rate}"
        );
    }
}

/// Ogg Vorbis: `Xiph.Org` VBR `-q`, ABR `-b`, `"Encoded with "` stripping,
/// multi-page comments with `METADATA_BLOCK_PICTURE`, and `COVERART`.
#[test]
fn reads_ogg_vorbis_options_and_multipage_pictures() {
    // Xiph.Org stereo 44100 VBR -> `-q 5`.
    let p1 = single_packet_page(2, 0, 0, &vorbis_id(2, 44_100, 0, 160_000, 0));
    let png = [7; 300].to_vec();
    let mbp = [
        b"METADATA_BLOCK_PICTURE=".as_slice(),
        base64_encode(&picture_block(b"image/png", &png)).as_bytes(),
    ]
    .concat();
    let c_pkt = comment_packet(
        b"\x03vorbis",
        b"Encoded with Xiph.Org libVorbis I",
        &[b"NOEQUALS", b"TITLE=Song", &mbp, &mbp, b"ARTIST=Band"],
    );
    // Split comment packet across two continuation pages (page 1 = 255 bytes
    // with no terminating <255 segment, page 2 = remaining bytes).
    assert!(c_pkt.len() > 260);
    let split = 255;
    let p2a = ogg_page(0, 0, 1, &[255], &c_pkt[..split]);
    let p2b = single_packet_page(1, 0, 2, &c_pkt[split..]);
    let audio_page = single_packet_page(0, 22_050, 3, &[0x55; 200]);
    let eos = single_packet_page(4, 44_100, 4, &[0x55; 20]);
    let file = [p1, p2a, p2b, audio_page, eos].concat();
    let meta = ogg(&file).unwrap();
    assert_eq!(lookup(&meta, "dataformat"), Some(&text("vorbis")));
    assert_eq!(lookup(&meta, "lossless"), Some(&Value::Bool(false)));
    assert_eq!(lookup(&meta, "channels"), Some(&Value::Int(2)));
    assert_eq!(lookup(&meta, "sample_rate"), Some(&Value::Int(44_100)));
    assert_eq!(lookup(&meta, "bitrate_mode"), Some(&text("vbr")));
    assert_eq!(
        lookup(&meta, "encoder"),
        Some(&text("Xiph.Org libVorbis I"))
    );
    assert_eq!(lookup(&meta, "encoder_options"), Some(&text("-q 5")));
    assert_eq!(lookup(&meta, "channelmode"), Some(&text("stereo")));
    assert_eq!(lookup(&meta, "fileformat"), Some(&text("ogg")));
    assert_eq!(lookup(&meta, "mime_type"), Some(&text("application/ogg")));
    assert_eq!(lookup(&meta, "title"), None);
    let Some(Value::Array(img)) = lookup(&meta, "image") else {
        panic!("expected PNG cover");
    };
    assert_eq!(lookup(img, "mime"), Some(&text("image/png")));
    assert_eq!(lookup(img, "data"), Some(&Value::String(png)));

    // Xiph.Org ABR (`max_br == u32::MAX`) -> `-b 128`, plus `COVERART` and
    // continuation triggered before comment size.
    let p1 = single_packet_page(2, 0, 0, &vorbis_id(1, 22_050, u32::MAX, 128_000, 0));
    let gif = [
        b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\x01\0\x01\0\0".as_slice(),
        b"\x02\x02D\x01\0;",
    ]
    .concat();
    let good_cov = [b"COVERART=".as_slice(), base64_encode(&gif).as_bytes()].concat();
    let c_pkt = comment_packet(
        b"\x03vorbis",
        b"Xiph.Org libVorbis",
        &[&good_cov, &good_cov],
    );
    // Cut right before the 4-byte size of the first comment so the
    // `file_pos < dataoffset + 4` continuation branch runs.
    let cut = 7 + 4 + b"Xiph.Org libVorbis".len() + 4;
    let p2a = ogg_page(0, 0, 1, &[cut as u8], &c_pkt[..cut]);
    let p2b = single_packet_page(1, 0, 2, &c_pkt[cut..]);
    let eos = single_packet_page(4, 22_050, 3, &[0x11; 100]);
    let file = [p1, p2a, p2b, eos].concat();
    let meta = ogg(&file).unwrap();
    assert_eq!(lookup(&meta, "bitrate_mode"), Some(&text("abr")));
    assert_eq!(lookup(&meta, "encoder_options"), Some(&text("-b 128")));
    let Some(Value::Array(img)) = lookup(&meta, "image") else {
        panic!("expected GIF COVERART");
    };
    assert_eq!(lookup(img, "mime"), Some(&text("image/gif")));

    // Multi-packet page 2 (comment packet + 4-byte setup packet on the same
    // page), 0-length comment right at `file_pos == dataoffset + 4`, and
    // `Xiph.Org` VBR mono (falls back to `Nominal bitrate: Nkbps`).
    let p1 = single_packet_page(2, 0, 0, &vorbis_id(1, 44_100, 0, 96_000, 0));
    let mut c_exact = b"\x03vorbis\x08\0\0\0Xiph.Org\x01\0\0\0\0\0\0\0".to_vec();
    let c_len = c_exact.len() as u8;
    c_exact.extend_from_slice(&[5, b'v', b'o', b'r', b'b']);
    let p2_multi = ogg_page(0, 0, 1, &[c_len, 5], &c_exact);
    let eos_multi = single_packet_page(4, 44_100, 2, &[0x22; 16]);
    let mut file_multi = [p1, p2_multi, eos_multi].concat();
    // Trailing literal `"OggS"` at EOF yields `strpos == 0` in PHP (no EOS page),
    // so bitrate falls back to `bitrate_nominal`.
    file_multi.extend_from_slice(b"OggS");
    let meta = ogg(&file_multi).unwrap();
    assert_eq!(lookup(&meta, "bitrate"), Some(&Value::Int(96_000)));
    assert_eq!(
        lookup(&meta, "encoder_options"),
        Some(&text("Nominal bitrate: 96kbps"))
    );

    // `audio_bytes == 0` (EOS starts at `avdataoffset`) falls back to nominal.
    let p1 = single_packet_page(2, 0, 0, &vorbis_id(2, 22_050, 0, 80_000, 0));
    let c_no_frame = b"\x03vorbis\x08\0\0\0Xiph.Org\0\0\0\0".to_vec();
    let p2_end = single_packet_page(0, 0, 1, &c_no_frame);
    let eos_at_end = single_packet_page(4, 22_050, 2, &[0; 8]);
    let meta = ogg(&[p1, p2_end, eos_at_end].concat()).unwrap();
    assert_eq!(lookup(&meta, "bitrate"), Some(&Value::Int(80_000)));
    assert_eq!(
        lookup(&meta, "encoder_options"),
        Some(&text("Nominal bitrate: 80kbps"))
    );
}

/// Ogg Opus (normal and WhatsApp `0xFF * 8` trailing EOS page) and bitrate
/// fallbacks when no `OggS` lies in the final 32 KiB.
#[test]
fn reads_ogg_opus_whatsapp_and_bitrate_fallbacks() {
    // Ogg Opus 6ch (no `channelmode`), version 1, input 44100 -> sample_rate 48000.
    let p1 = single_packet_page(2, 0, 0, &opus_head(1, 6, 44_100));
    let p2 = single_packet_page(0, 0, 1, &comment_packet(b"OpusTags", b"libopus 1.5", &[]));
    let data = single_packet_page(0, 48_000, 2, &[0xaa; 1000]);
    let eos = single_packet_page(4, 96_000, 3, &[0xbb; 50]);
    let file = [p1.clone(), p2.clone(), data.clone(), eos.clone()].concat();
    let meta = ogg(&file).unwrap();
    assert_eq!(lookup(&meta, "dataformat"), Some(&text("opus")));
    assert_eq!(lookup(&meta, "bitrate_mode"), Some(&text("vbr")));
    assert_eq!(lookup(&meta, "lossless"), Some(&Value::Bool(false)));
    assert_eq!(lookup(&meta, "channels"), Some(&Value::Int(6)));
    assert_eq!(
        lookup(&meta, "sample_rate_input"),
        Some(&Value::Int(44_100))
    );
    assert_eq!(lookup(&meta, "sample_rate"), Some(&Value::Int(48_000)));
    assert_eq!(lookup(&meta, "encoder"), Some(&text("libopus 1.5")));
    assert_eq!(lookup(&meta, "channelmode"), None);
    assert_eq!(
        lookup(&meta, "mime_type"),
        Some(&text("audio/ogg; codecs=opus"))
    );
    assert_eq!(lookup(&meta, "length"), Some(&Value::Int(2)));

    // WhatsApp Opus: trailing 27-byte page whose granule is `u64::MAX` at `len - 21..len - 13`.
    let wa_eos = ogg_page(4, u64::MAX, 4, &[], &[]);
    assert_eq!(&wa_eos[wa_eos.len() - 21..wa_eos.len() - 13], &[0xff; 8]);
    let wa_file = [p1, p2, data, eos, wa_eos].concat();
    let wa_meta = ogg(&wa_file).unwrap();
    assert_eq!(lookup(&wa_meta, "length"), Some(&Value::Int(2)));

    // No `OggS` in the last 32 KiB: Vorbis falls back to `bitrate_nominal`,
    // then `(min + max) / 2`, then no bitrate.
    let pad = vec![0x33u8; BUFFER_SIZE + 64];
    let p_nom = [
        single_packet_page(2, 0, 0, &vorbis_id(1, 22_050, 0, 64_000, 0)),
        single_packet_page(0, 0, 1, &comment_packet(b"\x03vorbis", b"enc", &[])),
        pad.clone(),
    ]
    .concat();
    assert_eq!(
        lookup(&ogg(&p_nom).unwrap(), "bitrate"),
        Some(&Value::Int(64_000))
    );

    let p_mm = [
        single_packet_page(2, 0, 0, &vorbis_id(0, 22_050, 160_000, 0, 64_000)),
        single_packet_page(0, 0, 1, &comment_packet(b"\x03vorbis", b"enc", &[])),
        pad.clone(),
    ]
    .concat();
    let mm_meta = ogg(&p_mm).unwrap();
    assert_eq!(lookup(&mm_meta, "bitrate"), Some(&Value::Int(112_000)));
    assert_eq!(lookup(&mm_meta, "compression_ratio"), None);

    let p_none = [
        single_packet_page(2, 0, 0, &vorbis_id(1, 22_050, 0, 0, u32::MAX)),
        single_packet_page(0, 0, 1, &comment_packet(b"\x03vorbis", b"enc", &[])),
        pad,
    ]
    .concat();
    let none_meta = ogg(&p_none).unwrap();
    assert_eq!(lookup(&none_meta, "bitrate_mode"), Some(&text("abr")));
    assert_eq!(lookup(&none_meta, "bitrate"), None);
    assert_eq!(lookup(&none_meta, "length"), None);
}

/// Refuses unported Ogg codecs, corrupt headers, bad continuation pages,
/// zero/negative EOS granules, and missing `Xiph.Org` nominal bitrate.
#[test]
fn refuses_unported_codecs_and_corrupt_ogg() {
    // Non-Vorbis/Opus codecs stay `Unported`.
    for payload in [
        b"fLaC\0\0\0\0".as_slice(),
        b"\x7fFLAC\x01\0\0\x01fLaC",
        b"Speex   1.2",
        b"\x80theora\x03\x02\x01",
        b"fishead\0\x03\0",
        b"unknown!",
    ] {
        let file = single_packet_page(2, 0, 0, payload);
        assert_eq!(ogg(&file), Err(Unported));
    }
    // Bad page 1 seqno, truncated segment table, truncated body, bad Vorbis/Opus.
    let bad_seq = single_packet_page(2, 0, 1, &vorbis_id(1, 22_050, 0, 0, 0));
    assert_eq!(ogg(&bad_seq), Err(Unported));
    assert_eq!(ogg(b"OggSshort"), Err(Unported));
    let mut trunc_table = ogg_page(2, 0, 0, &[10, 10, 10], &[]);
    trunc_table.truncate(28);
    assert_eq!(ogg(&trunc_table), Err(Unported));
    let mut trunc_body1 = ogg_page(2, 0, 0, &[50], &[0; 10]);
    trunc_body1.truncate(38);
    assert_eq!(ogg(&trunc_body1), Err(Unported));
    assert_eq!(
        ogg(&single_packet_page(2, 0, 0, b"\x01vorbisshort")),
        Err(Unported)
    );
    assert_eq!(
        ogg(&single_packet_page(2, 0, 0, &vorbis_id(1, 0, 0, 0, 0))),
        Err(Unported)
    );
    assert_eq!(
        ogg(&single_packet_page(2, 0, 0, b"OpusHeadshort")),
        Err(Unported)
    );
    for (ver, ch) in [(0, 1), (16, 1), (1, 0)] {
        let p = single_packet_page(2, 0, 0, &opus_head(ver, ch, 48_000));
        assert_eq!(ogg(&p), Err(Unported));
    }
    // Page 2 missing, non-`OggS`, wrong seqno, truncated, or Opus missing `OpusTags`.
    let p1_v = single_packet_page(2, 0, 0, &vorbis_id(1, 22_050, 0, 64_000, 0));
    let p1_o = single_packet_page(2, 0, 0, &opus_head(1, 1, 48_000));
    assert_eq!(ogg(&p1_v), Err(Unported));
    assert_eq!(ogg(&[p1_v.clone(), vec![0u8; 32]].concat()), Err(Unported));
    assert_eq!(
        ogg(&[p1_v.clone(), single_packet_page(0, 0, 2, b"\x03vorbis")].concat()),
        Err(Unported)
    );
    let mut trunc_p2 = ogg_page(0, 0, 1, &[50], &[0; 10]);
    trunc_p2.truncate(38);
    assert_eq!(ogg(&[p1_v.clone(), trunc_p2].concat()), Err(Unported));
    // Truncated `parse_ogg_comments` fields (vendor_len, vendor, count, size,
    // missing continuation before size/body, truncated continuation body, bad
    // `METADATA_BLOCK_PICTURE`, and unsupported picture MIME).
    for short_c in [
        b"\x03vorbis".as_slice(),
        b"\x03vorbis\x10\0\0\0ab",
        b"\x03vorbis\x02\0\0\0ab",
        b"\x03vorbis\x02\0\0\0ab\x01\0\0\0",
    ] {
        let p2 = single_packet_page(0, 0, 1, short_c);
        assert_eq!(ogg(&[p1_v.clone(), p2].concat()), Err(Unported));
    }
    let p2_need_len = single_packet_page(0, 0, 1, b"\x03vorbis\0\0\0\0\x01\0\0\0");
    let p3_tiny = single_packet_page(1, 0, 2, b"x");
    assert_eq!(
        ogg(&[p1_v.clone(), p2_need_len.clone(), p3_tiny].concat()),
        Err(Unported)
    );
    assert_eq!(ogg(&[p1_v.clone(), p2_need_len].concat()), Err(Unported));
    let mut p3_trunc = ogg_page(1, 0, 2, &[20], &[0; 4]);
    p3_trunc.truncate(32);
    let p2_need_body = single_packet_page(0, 0, 1, b"\x03vorbis\0\0\0\0\x01\0\0\0\x14\0\0\0ab");
    assert_eq!(
        ogg(&[p1_v.clone(), p2_need_body, p3_trunc].concat()),
        Err(Unported)
    );
    // A bad picture, a cover of no image type read here, and a text that
    // would come before the pictures.
    for bad in [
        &b"METADATA_BLOCK_PICTURE=AAAA"[..],
        b"COVERART=AAAA",
        b"picture=x",
    ] {
        let packet = comment_packet(b"\x03vorbis", b"enc", &[bad]);
        let eos = single_packet_page(4, 22_050, 2, &[1; 16]);
        assert_eq!(
            ogg(&[p1_v.clone(), single_packet_page(0, 0, 1, &packet), eos].concat()),
            Err(Unported)
        );
    }
    let bad_mime = [
        b"METADATA_BLOCK_PICTURE=".as_slice(),
        base64_encode(&picture_block(b"image/bmp", b"BM")).as_bytes(),
    ]
    .concat();
    let bad_mime_pkt = comment_packet(b"\x03vorbis", b"enc", &[&bad_mime]);
    let p2_bad_mime = single_packet_page(0, 0, 1, &bad_mime_pkt);
    let eos_ok = single_packet_page(4, 22_050, 2, &[1; 16]);
    assert_eq!(
        ogg(&[p1_v.clone(), p2_bad_mime, eos_ok].concat()),
        Err(Unported)
    );
    assert_eq!(
        ogg(&[
            p1_o,
            single_packet_page(0, 0, 1, b"NotOpusT\0\0\0\0\0\0\0\0")
        ]
        .concat()),
        Err(Unported)
    );
    // EOS granule 0 or past the integers a float holds, or `avdataend < avdataoffset`.
    let p2_v = single_packet_page(0, 0, 1, &comment_packet(b"\x03vorbis", b"enc", &[]));
    assert_eq!(
        ogg(&[
            p1_v.clone(),
            p2_v.clone(),
            single_packet_page(4, 0, 2, &[1; 8])
        ]
        .concat()),
        Err(Unported)
    );
    assert_eq!(
        ogg(&[
            p1_v.clone(),
            p2_v.clone(),
            single_packet_page(4, u64::MAX, 2, &[1; 8])
        ]
        .concat()),
        Err(Unported)
    );
    for (granule, read) in [(1 << 53, true), ((1 << 53) + 1, false)] {
        let eos = single_packet_page(4, granule, 2, &[1; 8]);
        let file = [p1_v.clone(), p2_v.clone(), eos].concat();
        assert_eq!(ogg(&file).is_ok(), read, "{granule}");
    }
    // No audio page after page 2 -> EOS IS page 2, so `eos.start < avdataoffset`.
    assert_eq!(ogg(&[p1_v.clone(), p2_v].concat()), Err(Unported));

    // Comment size > file length breaks loop cleanly (then avdataoffset > avdataend -> Err).
    let mut huge_c = b"\x03vorbis\0\0\0\0\x01\0\0\0".to_vec();
    huge_c.extend_from_slice(&999_999u32.to_le_bytes());
    let p2_huge = single_packet_page(0, 0, 1, &huge_c);
    assert_eq!(
        ogg(&[
            p1_v.clone(),
            p2_huge,
            single_packet_page(4, 1000, 2, &[1; 8])
        ]
        .concat()),
        Err(Unported)
    );

    // Bad continuation page (wrong seqno or 0-length first packet).
    let mut big_c = b"\x03vorbis\0\0\0\0\x01\0\0\0".to_vec();
    big_c.extend_from_slice(&20u32.to_le_bytes());
    big_c.extend_from_slice(b"AB");
    let p2_need = single_packet_page(0, 0, 1, &big_c);
    let bad_cont_seq = single_packet_page(1, 0, 9, &[0; 20]);
    assert_eq!(
        ogg(&[p1_v.clone(), p2_need.clone(), bad_cont_seq].concat()),
        Err(Unported)
    );
    let bad_cont_zero = ogg_page(1, 0, 2, &[0], &[]);
    assert_eq!(
        ogg(&[p1_v.clone(), p2_need, bad_cont_zero].concat()),
        Err(Unported)
    );

    // `Xiph.Org` with unset `bitrate_nominal` (`u32::MAX`) -> `Unported` for ABR and VBR.
    for (ch, sr, max_br) in [(1, 22_050, u32::MAX), (2, 44_100, 0)] {
        let p1 = single_packet_page(2, 0, 0, &vorbis_id(ch, sr, max_br, u32::MAX, 0));
        let p2 = single_packet_page(0, 0, 1, &comment_packet(b"\x03vorbis", b"Xiph.Org", &[]));
        let eos = single_packet_page(4, 44_100, 2, &[1; 20]);
        assert_eq!(ogg(&[p1, p2, eos].concat()), Err(Unported));
    }

    // `flac_comments` truncated inputs and bad picture.
    let mut pics = Pictures::default();
    for short in [
        b"".as_slice(),
        b"\x05\0\0\0abc",
        b"\0\0\0\0",
        b"\0\0\0\0\x01\0\0\0",
        b"\0\0\0\0\x01\0\0\0\x05\0\0\0ab",
        b"\0\0\0\0\x01\0\0\0\x1b\0\0\0METADATA_BLOCK_PICTURE=AAAA",
    ] {
        assert_eq!(flac_comments(short, &mut pics).err(), Some(Unported));
    }
    // A packet that ends on page `MAX_PAGE` is read, one on the next is not.
    const MAX_PAGES: usize = MAX_PAGE as usize - 1;
    let mut ok_pages = vec![p1_v.clone()];
    let mut start_ok = b"\x03vorbis\0\0\0\0\x01\0\0\0".to_vec();
    start_ok.extend_from_slice(&u32::try_from(MAX_PAGES).unwrap().to_le_bytes());
    ok_pages.push(ogg_page(0, 0, 1, &[start_ok.len() as u8], &start_ok));
    for seq in 2..=(MAX_PAGES as u32 + 1) {
        ok_pages.push(ogg_page(1, 0, seq, &[1], b"x"));
    }
    ok_pages.push(single_packet_page(
        4,
        22_050,
        MAX_PAGES as u32 + 2,
        &[1; 16],
    ));
    assert!(ogg(&ok_pages.concat()).is_ok());

    let mut pages = vec![p1_v];
    let mut start_c = b"\x03vorbis\0\0\0\0\x01\0\0\0".to_vec();
    start_c.extend_from_slice(&u32::try_from(MAX_PAGES + 1).unwrap().to_le_bytes());
    pages.push(ogg_page(0, 0, 1, &[start_c.len() as u8], &start_c));
    for seq in 2..=(MAX_PAGES as u32 + 2) {
        pages.push(ogg_page(1, 0, seq, &[1], b"x"));
    }
    assert_eq!(ogg(&pages.concat()), Err(Unported));

    // WhatsApp pattern with no prior `OggS`, short `< 21` byte tail, and truncated `OggS` page.
    let mut no_prev = vec![0u8; BUFFER_SIZE + 100];
    let wa = ogg_page(4, u64::MAX, 2, &[], &[]);
    no_prev.extend_from_slice(&wa);
    assert_eq!(last_page(&no_prev).err(), Some(Unported));
    assert_eq!(last_page(b"OggS\0\0\0\0").err(), Some(Unported));
    let mut trunc_eos = vec![0u8; 64];
    trunc_eos.extend_from_slice(b"OggS\0\0\0\0");
    assert_eq!(last_page(&trunc_eos).err(), Some(Unported));
}

/// Headers cut short, a rate of 0, and a last page that is no page.
#[test]
fn refuses_short_headers_and_a_broken_last_page() {
    let vorbis = vorbis_id(1, 22_050, 0, 64_000, 0);
    let opus = opus_head(1, 1, 48_000);
    let of = |head: &[u8], prefix: &[u8], rest: &[u8]| {
        let comments = comment_packet(prefix, b"enc", &[]);
        let (head, comments) = (
            single_packet_page(2, 0, 0, head),
            single_packet_page(0, 0, 1, &comments),
        );
        ogg(&[&head[..], &comments, rest].concat())
    };
    let end = single_packet_page(4, 22_050, 2, &[1; 8]);
    let (vorbis_tags, opus_tags) = (b"\x03vorbis", b"OpusTags");
    assert!(of(&vorbis, vorbis_tags, &end).is_ok());
    assert_eq!(of(&vorbis[..29], vorbis_tags, &end), Err(Unported));
    let no_rate = vorbis_id(1, 0, 0, 64_000, 0);
    assert_eq!(of(&no_rate, vorbis_tags, &end), Err(Unported));
    assert!(of(&opus, opus_tags, &end).is_ok());
    assert!(of(&opus[..16], opus_tags, &end).is_ok());
    assert_eq!(of(&opus[..15], opus_tags, &end), Err(Unported));

    for (version, channels) in [(0, 1), (16, 1), (1, 0)] {
        let head = opus_head(version, channels, 48_000);
        assert_eq!(of(&head, opus_tags, &end), Err(Unported));
    }
    assert!(of(&opus_head(15, 1, 48_000), opus_tags, &end).is_ok());

    // Only the last 32 KiB are searched.
    let filler = vec![1; BUFFER_SIZE];
    assert!(of(&vorbis, vorbis_tags, &filler).is_ok());
    let broken = [&filler[..], b"OggS\0\0\0"].concat();
    assert_eq!(of(&vorbis, vorbis_tags, &broken), Err(Unported));
    let empty = [filler, ogg_page(4, u64::MAX, 2, &[], b"")].concat();
    assert_eq!(of(&vorbis, vorbis_tags, &empty), Err(Unported));
}

/// A comment goes on in the first packet of the next page alone, and a page
/// of none ends the reading.
#[test]
fn reads_a_comment_on_from_page_to_page() {
    let head = single_packet_page(2, 0, 0, &vorbis_id(1, 22_050, 0, 64_000, 0));
    let packet = comment_packet(b"\x03vorbis", b"enc", &[&[b'x'; 60]]);
    let (first, rest) = packet.split_at(40);
    let end = single_packet_page(4, 22_050, 9, &[1; 8]);
    let of = |pages: &[Vec<u8>]| ogg(&[&head[..], &pages.concat(), &end].concat());
    let first = single_packet_page(0, 0, 1, first);
    let rest_at = |number| single_packet_page(1, 0, number, rest);
    assert!(of(&[first.clone(), rest_at(2)]).is_ok());
    assert_eq!(of(&[first.clone(), rest_at(3)]), Err(Unported));
    let none = ogg_page(1, 0, 2, &[0], b"");
    assert_eq!(of(&[first, none, rest_at(3)]), Err(Unported));

    // The second packet of the comments' page is not theirs.
    let short = &packet[..40];
    let body = [short, &[b'x'; 60]].concat();
    let two = ogg_page(0, 0, 1, &[40, 60], &body);
    assert_eq!(of(&[two]), Err(Unported));

    // The comments of Opus have a name of their own.
    let opus = single_packet_page(2, 0, 0, &opus_head(1, 1, 48_000));
    for (prefix, read) in [(b"OpusTags", true), (b"OpusTale", false)] {
        let tags = single_packet_page(0, 0, 1, &comment_packet(prefix, b"enc", &[]));
        assert_eq!(ogg(&[&opus[..], &tags, &end].concat()).is_ok(), read);
    }
}
