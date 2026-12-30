// SPDX-License-Identifier: AGPL-3.0-or-later

//! What getID3 makes of an audio or video upload, as
//! `wp_read_audio_metadata()` and `wp_read_video_metadata()` keep it:
//! HyScribe's own bounded readers of the container headers, each
//! for the files it reads as getID3 does and [`Unported`] for every other
//! shape. Matched to PHP by `reference/getid3/golden.sh`.

use hyscribe_phpser::{Key, Value};

use crate::meta::Unported;
use mp3::{Audio, Num};

mod encoder;
mod flac;
mod id3;
mod matroska;
mod mp3;
mod ogg;
mod quicktime;
mod tables;
mod wav;
mod zlib;

/// An entry of the metadata array.
type Entry = (Key, Value);

fn key(name: &str) -> Key {
    Key::String(name.into())
}

fn text(value: &str) -> Value {
    Value::String(value.as_bytes().to_vec())
}

/// A cover picture as getID3 keeps it among the comments.
#[derive(Clone)]
struct Cover {
    data: Vec<u8>,
    mime: Vec<u8>,
}

/// Whether PHP's `empty()` holds of a number.
fn zero(n: Option<Num>) -> bool {
    n.is_none_or(|n| n.float() == 0.0)
}

/// What `ChannelsBitratePlaytimeCalculations()` works on beside the audio.
struct Rates {
    /// Whether the video has a `dataformat`.
    named: bool,
    /// Whether the video has a width.
    wide: bool,
    /// The video's bitrate.
    video: Option<Num>,
    /// The file's `bitrate`.
    total: Option<Num>,
    /// `playtime_seconds`.
    seconds: Option<Num>,
}

impl Rates {
    /// `ChannelsBitratePlaytimeCalculations()` of a file with `bits` bits of
    /// audio and video, then the audio's compression ratio and `CleanUp()`.
    fn work_out(&mut self, audio: &mut Audio, bits: Num) {
        audio.set_channel_mode();
        let rate = audio.number("bitrate");
        let combined = [rate, self.video]
            .into_iter()
            .flatten()
            .fold(Num::Int(0), Num::add);
        if combined.float() > 0.0 && zero(self.total) {
            self.total = Some(combined);
        }
        // The audio's bitrate is no total of 0, which is not set above.
        let same = rate
            .zip(self.total)
            .filter(|(audio, total)| audio.float() == total.float());
        let timed = self.seconds.filter(|seconds| seconds.float() > 0.0);
        if let (true, true, Some((audio, _)), Some(seconds)) =
            (self.named, zero(self.video), same, timed)
        {
            let total = Num::Float(bits.div(seconds).float().round());
            self.total = Some(total);
            self.video = Some(total.sub(audio));
        }
        if self.seconds.is_none_or(|seconds| seconds.float() <= 0.0) && !zero(self.total) {
            self.seconds = self.total.map(|total| bits.div(total));
        }
        let seconds = self.seconds.filter(|seconds| !zero(Some(*seconds)));
        if let (None, Some(seconds)) = (self.total, seconds) {
            self.total = Some(bits.div(seconds));
        }
        if let (Some(total), true, true) = (self.total, audio.is_empty("bitrate"), zero(self.video))
        {
            if !self.wide {
                audio.set("bitrate", total.value());
            } else if audio.is_empty("dataformat") {
                self.video = Some(total);
            }
        }
        audio.set_compression_ratio();
        audio.clean_up();
    }
}

/// `getid3_lib::PlaytimeString()`.
fn playtime_string(seconds: f64) -> String {
    let seconds = seconds.abs().round();
    let hours = (seconds / 3600.0).floor();
    let minutes = ((seconds - 3600.0 * hours) / 60.0).floor();
    let rest = (seconds - 3600.0 * hours - 60.0 * minutes).round();
    let (hours, minutes, rest) = (hours as i64, minutes as i64, rest as i64);
    match hours {
        0 => format!("{minutes}:{rest:02}"),
        _ => format!("{hours}:{minutes:02}:{rest:02}"),
    }
}

/// The entries `wp_read_audio_metadata()` adds to what getID3 gives the
/// audio: the file's size, getID3's type for it if any, and its length
/// where `playtime_seconds` is non-zero.
fn file_entries(entries: &mut Vec<Entry>, size: usize, mime: Option<&str>, seconds: f64) {
    entries.push((key("filesize"), Value::Int(size as i64)));
    entries.extend(mime.map(|mime| (key("mime_type"), text(mime))));
    if seconds != 0.0 {
        entries.push((key("length"), Value::Int(seconds.round() as i64)));
        entries.push((key("length_formatted"), text(&playtime_string(seconds))));
    }
}

/// `wp_add_id3_tag_data()` of the ID3v2 and ID3v1 tags, `host` for
/// `wp_kses_post()`.
fn append_id3_tags(
    entries: &mut Vec<Entry>,
    v2: Option<id3::V2>,
    v1: Option<id3::Tag>,
    host: &[u8],
) {
    let tags = [v2.as_ref().map(|v2| &v2.tag), v1.as_ref()];
    let chosen = tags
        .into_iter()
        .flatten()
        .find(|tag| !tag.comments.is_empty());
    for (name, list) in chosen.iter().flat_map(|tag| &tag.comments) {
        let Some(first) = list.first().filter(|_| name != b"length") else {
            continue;
        };
        let value = Value::String(hyscribe_render::kses::wp_kses_post(first, host));
        // No tag's key is one of the audio's.
        entries.push((Key::String(name.clone()), value));
    }
    if let Some(picture) = v2.and_then(|v2| v2.tag.picture) {
        entries.push((
            key("image"),
            Value::Array(vec![
                (key("data"), Value::String(picture.data)),
                (key("mime"), text(picture.mime)),
                (key("width"), Value::Int(i64::from(picture.width))),
                (key("height"), Value::Int(i64::from(picture.height))),
            ]),
        ));
    }
}

/// The `comments.picture` branch of `wp_add_id3_tag_data()`: the first
/// picture, [`Unported`] for a type the cover attachment does not take.
fn append_cover(entries: &mut Vec<Entry>, cover: Option<Cover>) -> Result<(), Unported> {
    let Some(cover) = cover.filter(|cover| !id3::empty(&cover.data)) else {
        return Ok(());
    };
    if !matches!(
        cover.mime.as_slice(),
        b"image/gif" | b"image/jpeg" | b"image/png" | b"image/webp"
    ) {
        return Err(Unported);
    }
    entries.push((
        key("image"),
        Value::Array(vec![
            (key("data"), Value::String(cover.data)),
            (key("mime"), Value::String(cover.mime)),
        ]),
    ));
    Ok(())
}

/// Whether the file holds a tag at one of the fixed offsets getID3 reads
/// (ID3v2 at the start, ID3v1 128 or 256 bytes from the end, APE 32 or
/// 160 bytes from the end, Lyrics3 at the end or before an ID3v1 tag).
fn untrusted(bytes: &[u8]) -> bool {
    let at_end = |back: usize, tag: &[u8]| {
        bytes
            .len()
            .checked_sub(back)
            .and_then(|from| bytes.get(from..))
            .is_some_and(|rest| rest.starts_with(tag))
    };
    let lyrics = bytes
        .get(bytes.len().saturating_sub(143)..)
        .unwrap_or_default();
    bytes.starts_with(b"ID3")
        || at_end(128, b"TAG")
        || at_end(256, b"TAG")
        || at_end(32, b"APETAGEX")
        || at_end(160, b"APETAGEX")
        || bytes.ends_with(b"LYRICSEND")
        || bytes.ends_with(b"LYRICS200")
        || matches!(lyrics.get(6..15), Some(b"LYRICSEND" | b"LYRICS200"))
}

/// Whether `bytes` matches getID3's `mod` or `s3m` patterns, which sit
/// ahead of `matroska`, `mpeg`, `ogg`, `quicktime` and `riff` in
/// `GetFileFormatArray()`.
fn has_mod_or_s3m(bytes: &[u8]) -> bool {
    bytes.get(44..48) == Some(b"SCRM") || bytes.get(1080..1084) == Some(b"M.K.")
}

/// The type getID3 gives an audio file whose module WordPress left out of
/// its copy (MIDI, AAC in ADTS or ADIF): it names the type and stops, so
/// the metadata is the size and the type alone.
fn audio_without_module(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [b'M', b'T', b'h', b'd', ..] => Some("audio/midi"),
        [b'A', b'D', b'I', b'F', ..] | [0xff, 0xf0 | 0xf1 | 0xf8 | 0xf9, ..] => Some("audio/aac"),
        _ => None,
    }
}

/// The metadata of a file whose format getID3's copy has no module for.
fn named_only(bytes: &[u8], mime: &str) -> Vec<Entry> {
    let mut entries = Vec::new();
    file_entries(&mut entries, bytes.len(), Some(mime), 0.0);
    entries
}

/// The metadata of an MP3 file as `wp_read_audio_metadata()` keeps it:
/// getID3's audio array, the file's own entries, then the ID3 tag's
/// comments (`wp_add_id3_tag_data()`, where `host` is the uploads host for
/// `wp_kses_post()`) and the first picture.
fn mp3_metadata(bytes: &[u8], host: &[u8]) -> Result<Vec<Entry>, Unported> {
    let found = mp3::analyze(bytes)?;
    let mut entries = found.audio;
    entries.push((key("fileformat"), text(found.format)));
    // The length is never 0: the audio after the header frame has bytes.
    let size = bytes.len();
    file_entries(
        &mut entries,
        size,
        Some("audio/mpeg"),
        found.seconds.float(),
    );
    append_id3_tags(&mut entries, found.v2, found.v1, host);
    Ok(entries)
}

/// `wp_read_audio_metadata( $file )` of an audio file's `bytes`, the
/// array it stores; [`Unported`] for a file getID3 reads in ways not
/// ported here. `host` is the uploads URL's host, for `wp_kses_post()`.
pub fn wp_read_audio_metadata(bytes: &[u8], host: &[u8]) -> Result<Vec<Entry>, Unported> {
    if let Ok(entries) = mp3_metadata(bytes, host) {
        return Ok(entries);
    }
    if untrusted(bytes) {
        return Err(Unported);
    }
    if bytes.starts_with(b"fLaC") {
        return flac::flac(bytes);
    }
    if let Some(mime) = audio_without_module(bytes) {
        return Ok(named_only(bytes, mime));
    }
    if has_mod_or_s3m(bytes) {
        return Err(Unported);
    }
    if bytes.starts_with(b"\x1a\x45\xdf\xa3") {
        return matroska::audio(bytes);
    }
    if bytes.starts_with(b"OggS") {
        return ogg::ogg(bytes);
    }
    if quicktime::quicktime(bytes) {
        return quicktime::audio(bytes);
    }
    if bytes.starts_with(b"RIFF") {
        return wav::wav(bytes, host);
    }
    Err(Unported)
}

/// `wp_read_video_metadata( $file )` of a video file's `bytes`, the array
/// it stores; [`Unported`] for a file getID3 reads in ways not ported here.
pub fn wp_read_video_metadata(bytes: &[u8]) -> Result<Vec<Entry>, Unported> {
    if untrusted(bytes) || has_mod_or_s3m(bytes) {
        return Err(Unported);
    }
    if bytes.starts_with(b"\x1a\x45\xdf\xa3") {
        return matroska::video(bytes);
    }
    if quicktime::quicktime(bytes) {
        return quicktime::video(bytes);
    }
    if matches!(bytes, [0, 0, 1, 0xb3 | 0xba, ..]) {
        return Ok(named_only(bytes, "video/mpeg"));
    }
    Err(Unported)
}

#[cfg(test)]
mod tests;
