// SPDX-License-Identifier: AGPL-3.0-or-later
// Ported from getID3() by James Heinrich (https://www.getid3.org), which offers its
// code under the GNU GPL version 3 among other licences; taken under that one.

//! A WAVE file as getID3's `audio-video.riff` module reads it: the `fmt `
//! chunk (any `wFormatTag` and channel count), the `data` chunk, unknown
//! chunks and `LIST` chunks passed over, and an embedded `id3 ` (`ID3 `,
//! `tag `) chunk read with the ID3v2 parser. WAVE files whose `data` holds
//! MPEG, AC-3, DTS or WavPack frames or whose format is LiteWave or AC-3
//! are left as [`Unported`].

use hyscribe_phpser::Value;

use super::mp3::Audio;
use super::{Entry, append_id3_tags, file_entries, id3, key, tables, text};
use crate::fileinfo::le32;
use crate::meta::Unported;

/// The most chunks walked in a WAVE file.
const MAX_CHUNKS: usize = 4096;

/// `ParseRIFF()` skips reading a `fmt ` chunk of 1 MiB or more.
const MAX_FMT: usize = 1 << 20;

/// `LittleEndian2Int( substr( $data, $at, $n ) )`.
fn le(data: &[u8], at: usize, n: usize) -> i64 {
    let rest = data.get(at..).unwrap_or_default();
    let part = rest.get(..n).unwrap_or(rest);
    part.iter().rev().fold(0, |n, &b| n * 256 + i64::from(b))
}

/// What `getid3_riff::parseWAVEFORMATex()` gives beside `raw`.
pub(super) fn wave_format(data: &[u8]) -> [(&'static str, Value); 5] {
    [
        ("codec", text(tables::wformat_tag(le(data, 0, 2) as u16))),
        ("channels", Value::Int(le(data, 2, 2))),
        ("sample_rate", Value::Int(le(data, 4, 4))),
        ("bitrate", Value::Int(le(data, 8, 4) * 8)),
        ("bits_per_sample", Value::Int(le(data, 14, 2))),
    ]
}

/// The four DTS syncwords `ParseRIFF()` looks for at the start of `data`.
const DTS_SYNCWORDS: &[&[u8]] = &[
    b"\x7f\xfe\x80\x01",
    b"\xfe\x7f\x01\x80",
    b"\x1f\xff\xe8\x00",
    b"\xff\x1f\x00\xe8",
];

/// Whether `ParseRIFF()` may hand the `data` chunk starting with `test` to
/// its MPEG, AC-3, DTS or WavPack reader.
fn embedded_audio(test: &[u8]) -> bool {
    let mp3 = matches!(
        test,
        [
            0xff,
            0xe2..=0xe7 | 0xf2..=0xf7 | 0xfa..=0xff,
            third @ 0x00..=0xeb,
            ..,
        ] if third & 0x0c != 0x0c
    );
    let ac3 = test.starts_with(b"\x0b\x77") || test.get(8..10) == Some(b"\x77\x0b");
    let dts = DTS_SYNCWORDS.iter().any(|sync| test.starts_with(sync));
    mp3 || ac3 || dts || test.starts_with(b"wvpk")
}

/// The names of the chunks the metadata comes from.
const READ: [&[u8]; 5] = [b"fmt ", b"data", b"id3 ", b"ID3 ", b"tag "];

/// Passes over a `LIST` chunk, [`Unported`] where its chunks do not end with
/// it or one of them could change the metadata.
fn list_chunk(b: &[u8], at: usize, size: usize, count: &mut usize) -> Result<(), Unported> {
    let listname = b.get(at..at + 4).ok_or(Unported)?;
    let media = [b"movi", b"rec "];
    if size < 4
        || READ.contains(&listname)
        || media
            .iter()
            .any(|name| listname.eq_ignore_ascii_case(*name))
    {
        return Err(Unported);
    }
    let end = at.saturating_add(size);
    let bound = b.len().min(end);
    let mut sub = at + 4;
    while sub < bound {
        *count += 1;
        if *count > MAX_CHUNKS {
            return Err(Unported);
        }
        let id = b.get(sub..sub + 4).ok_or(Unported)?;
        if id == b"LIST" || READ.contains(&id) {
            return Err(Unported);
        }
        let len = le32(b, sub + 4).ok_or(Unported)?;
        if len == 0 && id != b"JUNK" {
            return Err(Unported);
        }
        let padded = len.saturating_add(len & 1);
        sub = sub.saturating_add(8).saturating_add(padded);
    }
    if sub != end {
        return Err(Unported);
    }
    Ok(())
}

/// The chunks of a file the metadata comes from.
struct Found<'a> {
    fmt: Option<&'a [u8]>,
    /// The length of the first `data` chunk.
    data: Option<usize>,
    /// Where the ID3v2 tag starts.
    id3: Option<usize>,
}

/// The chunks as `ParseRIFF()` finds them.
fn chunks(b: &[u8]) -> Result<Found<'_>, Unported> {
    if b.get(8..12) != Some(b"WAVE") {
        return Err(Unported);
    }
    let next = match le32(b, 4).unwrap_or(0) {
        0 => b.len(),
        size => size.saturating_add(8),
    };
    let max_offset = b.len().min(next);
    let mut fmt: Option<Option<&[u8]>> = None;
    let mut data = None;
    let mut last_data_end = b.len();
    // `id3 `, else `ID3 `, else `tag `.
    let mut tags = [None; 3];
    let mut count = 0;
    let mut at = 12;
    while at < max_offset {
        count += 1;
        if count > MAX_CHUNKS {
            return Err(Unported);
        }
        let Some(id) = b.get(at..at + 4) else {
            break;
        };
        let raw_len = le32(b, at + 4).ok_or(Unported)?;
        at += 8;
        let chunk_len = if raw_len != 0 {
            raw_len
        } else if id == b"JUNK" {
            0
        } else if id == b"data" {
            if data.is_some() {
                return Err(Unported);
            }
            b.len().saturating_sub(at)
        } else {
            break;
        };
        let size = chunk_len.saturating_add(chunk_len & 1);
        match id {
            b"LIST" => list_chunk(b, at, size, &mut count)?,
            b"data" => {
                let test = b
                    .get(at..b.len().min(at.saturating_add(36)))
                    .unwrap_or_default();
                if embedded_audio(test) {
                    return Err(Unported);
                }
                data.get_or_insert(size);
                last_data_end = at.saturating_add(size);
            }
            b"fmt " => {
                fmt.get_or_insert_with(|| {
                    (size < MAX_FMT).then(|| {
                        let end = b.len().min(at.saturating_add(size));
                        b.get(at..end).unwrap_or_default()
                    })
                });
            }
            b"id3 " => {
                tags[0].get_or_insert(at);
            }
            b"ID3 " => {
                tags[1].get_or_insert(at);
            }
            b"tag " => {
                tags[2].get_or_insert(at);
            }
            _ => {}
        }
        at = at.saturating_add(size);
    }
    let bound = b.len().min(last_data_end);
    if next < bound {
        let rest = b.get(next..).unwrap_or_default();
        let divx = b.len() == next.saturating_add(128) && b.ends_with(b"DIVXTAG");
        if matches!(rest.get(..4), Some(b"RIFF" | b"AMV " | b"JUNK" | b"IDVX")) || divx {
            return Err(Unported);
        }
    }
    Ok(Found {
        fmt: fmt.flatten(),
        data,
        id3: tags.into_iter().flatten().next(),
    })
}

/// The metadata of a WAVE file as `wp_read_audio_metadata()` keeps it.
pub(super) fn wav(b: &[u8], host: &[u8]) -> Result<Vec<Entry>, Unported> {
    let mut found = chunks(b)?;
    let mut audio = Audio::default();
    audio.set("dataformat", text("wav"));
    audio.set("bitrate_mode", text("cbr"));
    let mut seconds = 0.0;
    if let Some(fmt) = found.fmt {
        // LiteWave and AC-3 have readers of their own; of no bytes PHP makes
        // `false`.
        let tag = le(fmt, 0, 2);
        if fmt.is_empty() || matches!(tag, 0x08ae | 0x2000) {
            return Err(Unported);
        }
        audio.set("wformattag", Value::Int(tag));
        let bitrate = le(fmt, 8, 4) * 8;
        if bitrate == 0 {
            // PHP stops here, before the tag.
            found.id3 = None;
        } else {
            for (name, value) in wave_format(fmt) {
                audio.set(name, value);
            }
            let lossless = found.data.is_some() && tag == 1;
            audio.set("lossless", Value::Bool(lossless));
            audio.set_channel_mode();
            audio.set_compression_ratio();
            audio.clean_up();
            seconds = found.data.unwrap_or(b.len()) as f64 * 8.0 / bitrate as f64;
        }
    }
    let mut entries = audio.0;
    entries.push((key("fileformat"), text("wav")));
    file_entries(&mut entries, b.len(), Some("audio/wav"), seconds);
    if let Some(at) = found.id3 {
        let v2 = id3::id3v2(b.get(at..).unwrap_or_default())?;
        append_id3_tags(&mut entries, v2, None, host);
    }
    Ok(entries)
}

#[cfg(test)]
mod tests;
