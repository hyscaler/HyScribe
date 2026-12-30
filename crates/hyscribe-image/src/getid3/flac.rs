// SPDX-License-Identifier: AGPL-3.0-or-later
// Ported from getID3() by James Heinrich (https://www.getid3.org), which offers its
// code under the GNU GPL version 3 among other licences; taken under that one.

//! A FLAC file as getID3's `audio.flac` module reads it: the `STREAMINFO`,
//! `VORBIS_COMMENT` and `PICTURE` metadata blocks (also reused by Matroska
//! for `A_FLAC` tracks and by Ogg for `METADATA_BLOCK_PICTURE` comments).

use hyscribe_phpser::Value;

use super::mp3::{Audio, Num};
use super::{Cover, Entry, append_cover, file_entries, id3, key, ogg, text};
use crate::meta::Unported;

/// The most metadata blocks walked in a FLAC header.
const MAX_BLOCKS: usize = 1024;

/// What is kept of `$info['flac']['PICTURE']`.
#[derive(Default)]
pub(super) struct Pictures {
    /// The first, which every `METADATA_BLOCK_PICTURE` comment copies.
    pub first: Option<Cover>,
    /// The first with data, which `parseMETAdata()` adds to the comments.
    filled: Option<Cover>,
}

impl Pictures {
    pub(super) fn push(&mut self, picture: Cover) {
        if self.filled.is_none() && !id3::empty(&picture.data) {
            self.filled = Some(picture.clone());
        }
        self.first.get_or_insert(picture);
    }
}

fn be32(b: &[u8], at: usize) -> Result<usize, Unported> {
    let chunk = b
        .get(at..)
        .and_then(<[u8]>::first_chunk::<4>)
        .ok_or(Unported)?;
    Ok(u32::from_be_bytes(*chunk) as usize)
}

/// `getid3_flac::parsePICTURE()`. The fields of a metadata block must fill
/// it (`exact`), as PHP reads the next block from where they end.
pub(super) fn parse_picture(data: &[u8], exact: bool) -> Result<Cover, Unported> {
    let mime_len = be32(data, 4)?;
    let mime_end = 8usize.saturating_add(mime_len);
    let mime = data.get(8..mime_end).ok_or(Unported)?;
    let descr_len = be32(data, mime_end)?;
    // The image's size and colours take 16 bytes.
    let data_len_at = mime_end
        .saturating_add(4)
        .saturating_add(descr_len)
        .saturating_add(16);
    let data_len = be32(data, data_len_at)?;
    let pic_start = data_len_at.saturating_add(4);
    let pic_end = pic_start.saturating_add(data_len);
    let pic = data.get(pic_start..pic_end).ok_or(Unported)?;
    if exact && pic_end != data.len() {
        return Err(Unported);
    }
    Ok(Cover {
        data: pic.to_vec(),
        mime: mime.to_vec(),
    })
}

/// `str_replace( 'reference ', '', $vendor )`.
fn strip_reference(vendor: &[u8]) -> Vec<u8> {
    const NEEDLE: &[u8] = b"reference ";
    let mut out = Vec::with_capacity(vendor.len());
    let mut at = 0;
    while let Some(rest) = vendor.get(at..).filter(|rest| !rest.is_empty()) {
        if rest.starts_with(NEEDLE) {
            at += NEEDLE.len();
        } else {
            out.extend(rest.first());
            at += 1;
        }
    }
    out
}

/// The file as `getid3_flac::Analyze()` reads it.
struct Parsed {
    audio: Audio,
    seconds: f64,
    cover: Option<Cover>,
}

/// `getid3_flac::Analyze()` of `b`, as Matroska calls it for a track's
/// `CodecPrivate` where `matroska`.
fn analyze(b: &[u8], matroska: bool) -> Result<Parsed, Unported> {
    if !b.starts_with(b"fLaC") {
        return Err(Unported);
    }
    let mut audio = Audio::default();
    audio.set("dataformat", text("flac"));
    audio.set("bitrate_mode", text("vbr"));
    audio.set("lossless", Value::Bool(true));
    let mut at = 4;
    let mut data_at = 0;
    let mut blocks = 0;
    let mut pictures = Pictures::default();
    let mut comments: Option<ogg::Comments> = None;
    let mut seconds = None;
    while let Some(&[head, high, middle, low]) = b.get(at..).and_then(<[u8]>::first_chunk) {
        blocks += 1;
        if blocks > MAX_BLOCKS {
            return Err(Unported);
        }
        let kind = head & 0x7f;
        let start = at + 4;
        let end = start + u32::from_be_bytes([0, high, middle, low]) as usize;
        // A block past the end stops PHP, as does an empty one it cannot name.
        let Some(body) = b
            .get(start..end)
            .filter(|body| !body.is_empty() || kind <= 6)
        else {
            break;
        };
        match kind {
            _ if body.is_empty() => {}
            0 => {
                // PHP keeps both of two such blocks in part.
                if seconds.is_some() {
                    return Err(Unported);
                }
                let fields = body.first_chunk::<34>().ok_or(Unported)?;
                let word = fields[10..]
                    .first_chunk()
                    .map_or(0, |word| i64::from_be_bytes(*word));
                // The rate's 20 bits are the highest of the word.
                let rate = (word >> 44) & 0xf_ffff;
                if rate == 0 {
                    return Err(Unported);
                }
                audio.set("sample_rate", Value::Int(rate));
                audio.set("channels", Value::Int(((word >> 41) & 7) + 1));
                audio.set("bits_per_sample", Value::Int(((word >> 36) & 0x1f) + 1));
                let samples = word & 0xf_ffff_ffff;
                let playtime = Num::Int(samples).div(Num::Int(rate));
                if samples > 0 && !matroska {
                    let bits = Num::Int((b.len() - data_at) as i64 * 8);
                    audio.set("bitrate", bits.div(playtime).value());
                }
                seconds = Some(playtime.float());
            }
            4 => {
                // PHP keeps the comments of the last such block alone.
                if comments.is_some() {
                    return Err(Unported);
                }
                comments = Some(ogg::flac_comments(body, &mut pictures)?);
            }
            6 => pictures.push(parse_picture(body, true)?),
            _ => {}
        }
        at = end;
        if !body.is_empty() {
            data_at = at;
        }
        if head & 0x80 != 0 {
            break;
        }
    }
    let mut cover = None;
    if let Some(comments) = comments {
        if !id3::empty(&comments.vendor) {
            audio.set("encoder", Value::String(strip_reference(&comments.vendor)));
        }
        cover = comments.cover;
    }
    Ok(Parsed {
        audio,
        seconds: seconds.unwrap_or(0.0),
        cover: cover.or(pictures.filled),
    })
}

/// The metadata of a FLAC file as `wp_read_audio_metadata()` keeps it.
pub(super) fn flac(b: &[u8]) -> Result<Vec<Entry>, Unported> {
    let mut parsed = analyze(b, false)?;
    parsed.audio.set_channel_mode();
    parsed.audio.set_compression_ratio();
    let mut entries = parsed.audio.0;
    entries.push((key("fileformat"), text("flac")));
    file_entries(&mut entries, b.len(), Some("audio/flac"), parsed.seconds);
    append_cover(&mut entries, parsed.cover)?;
    Ok(entries)
}

/// The audio of a Matroska track's `CodecPrivate`
/// (`getid3_flac::AnalyzeString()`).
pub(super) fn matroska_flac(codec_private: &[u8]) -> Result<Audio, Unported> {
    Ok(analyze(codec_private, true)?.audio)
}

#[cfg(test)]
mod tests;
