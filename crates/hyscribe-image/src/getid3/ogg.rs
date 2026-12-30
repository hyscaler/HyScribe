// SPDX-License-Identifier: AGPL-3.0-or-later
// Ported from getID3() by James Heinrich (https://www.getid3.org), which offers its
// code under the GNU GPL version 3 among other licences; taken under that one.

//! An Ogg Vorbis or Ogg Opus file as getID3's `audio.ogg` module reads it:
//! the identification page, the Vorbis or Opus comment packet (across
//! continuation pages), embedded `METADATA_BLOCK_PICTURE` and `COVERART`
//! pictures, and the end-of-stream page's sample count. Ogg streams of
//! other codecs (FLAC, Speex, Theora, Skeleton) stay [`Unported`].

use hyscribe_phpser::{Value, base64_decode};

use super::flac::{self, Pictures};
use super::mp3::{Audio, Num};
use super::{Cover, Entry, append_cover, file_entries, id3, key, text, zero};
use crate::fileinfo::le32;
use crate::header::getimagesize;
use crate::meta::Unported;

/// `getID3::FREAD_BUFFER_SIZE`.
const BUFFER_SIZE: usize = 32_768;

/// Where `ParseVorbisComments()` itself stops: it counts the rest as audio.
const MAX_COMMENTS: usize = 10_000;

/// The last page number a comment packet may reach.
const MAX_PAGE: u64 = 4097;

/// The rates of a Vorbis identification header, `None` where unset
/// (`0xFFFFFFFF`).
pub(super) struct Bitrates {
    max: Option<i64>,
    pub nominal: Option<i64>,
    min: Option<i64>,
}

/// `getid3_ogg::ParseVorbisPageHeader()`, which fills in `audio`.
pub(super) fn vorbis_header(data: &[u8], audio: &mut Audio) -> Result<Bitrates, Unported> {
    let header = data.first_chunk::<30>().ok_or(Unported)?;
    let number = |at| le32(header, at).unwrap_or_default() as i64;
    let sample_rate = number(12);
    if sample_rate == 0 {
        return Err(Unported);
    }
    let rate = |at| Some(number(at)).filter(|&rate| rate != i64::from(u32::MAX));
    let rates = Bitrates {
        max: rate(16),
        nominal: rate(20),
        min: rate(24),
    };
    audio.set("dataformat", text("vorbis"));
    audio.set("lossless", Value::Bool(false));
    audio.set("channels", Value::Int(i64::from(header[11])));
    audio.set("sample_rate", Value::Int(sample_rate));
    audio.set("bitrate_mode", text(rates.mode()));
    Ok(rates)
}

impl Bitrates {
    fn mode(&self) -> &'static str {
        if self.max.is_none() || self.min.is_none() {
            "abr"
        } else {
            "vbr"
        }
    }
}

/// A comment packet as `ParseVorbisComments()` reads it.
pub(super) struct Comments {
    pub vendor: Vec<u8>,
    /// The first of `comments['picture']`.
    pub cover: Option<Cover>,
    /// Where the last comment ends in the file (`avdataoffset`).
    end: usize,
}

/// The picture a `KEY=VALUE` comment adds to `comments['picture']`.
fn comment_picture(comment: &[u8], pictures: &mut Pictures) -> Result<Option<Cover>, Unported> {
    let mut parts = comment.splitn(2, |&b| b == b'=');
    let (Some(name), Some(value)) = (parts.next(), parts.next()) else {
        return Ok(None);
    };
    match name.to_ascii_uppercase().as_slice() {
        b"METADATA_BLOCK_PICTURE" => {
            pictures.push(flac::parse_picture(&base64_decode(value), false)?);
            Ok(pictures.first.clone())
        }
        b"COVERART" => {
            let data = base64_decode(value);
            // PHP passes over what is no image, and knows types not read here.
            let mime = getimagesize(&data).ok_or(Unported)?.kind.mime().into();
            Ok(Some(Cover { data, mime }))
        }
        // Its text would come before the pictures.
        name if id3::trim(name) == b"PICTURE" => Err(Unported),
        _ => Ok(None),
    }
}

/// The comments of FLAC's `VORBIS_COMMENT` block `data`.
pub(super) fn flac_comments(data: &[u8], pictures: &mut Pictures) -> Result<Comments, Unported> {
    Packet {
        file: b"",
        pos: data.len(),
        page: 1,
        data: data.to_vec(),
        shift: 0,
    }
    .comments(0, pictures)
}

/// A page as `ParseOggPageHeader()` reads it.
struct Page {
    start: usize,
    header_end: usize,
    end: usize,
    granule: u64,
    number: u64,
    /// The length of the first packet's segments (`OggPageSegmentLength()`).
    packet: usize,
}

/// The page at `start`.
fn page_at(b: &[u8], start: usize) -> Option<Page> {
    let header = b.get(start..).and_then(<[u8]>::first_chunk::<27>)?;
    if !header.starts_with(b"OggS") {
        return None;
    }
    let field = |at| le32(header, at).unwrap_or_default() as u64;
    let header_end = start + 27 + usize::from(header[26]);
    let table = b.get(start + 27..header_end)?;
    let length = |segments: &[u8]| segments.iter().map(|&n| usize::from(n)).sum::<usize>();
    let first = table
        .iter()
        .position(|&n| n < 255)
        .map_or(table.len(), |at| at + 1);
    Some(Page {
        start,
        header_end,
        end: header_end + length(table),
        granule: field(6) + (field(10) << 32),
        number: field(18),
        packet: length(table.get(..first).unwrap_or_default()),
    })
}

/// A comment packet and the pages it goes on in.
struct Packet<'a> {
    file: &'a [u8],
    /// Where the reading of the file stands.
    pos: usize,
    /// The number of the last page read.
    page: u64,
    /// The packet's bytes read, without the pages' headers.
    data: Vec<u8>,
    /// What an offset in `data` lacks to be one in the file.
    shift: usize,
}

impl Packet<'_> {
    fn next_page(&mut self) -> Result<(), Unported> {
        self.page += 1;
        let page = page_at(self.file, self.pos)
            .filter(|page| page.number == self.page && page.packet > 0 && page.number <= MAX_PAGE)
            .ok_or(Unported)?;
        self.pos = page.header_end + page.packet;
        let more = self.file.get(page.header_end..self.pos).ok_or(Unported)?;
        self.data.extend_from_slice(more);
        self.shift += page.header_end - page.start;
        Ok(())
    }

    /// `ParseVorbisComments()` from `at` in the packet.
    fn comments(mut self, at: usize, pictures: &mut Pictures) -> Result<Comments, Unported> {
        let vendor_at = at + 4;
        let vendor_end = vendor_at + le32(&self.data, at).ok_or(Unported)?;
        let vendor = self
            .data
            .get(vendor_at..vendor_end)
            .ok_or(Unported)?
            .to_vec();
        let count = le32(&self.data, vendor_end).ok_or(Unported)?;
        let mut at = vendor_end + 4;
        let mut end = self.shift + at;
        let mut cover = None;
        for _ in 0..count.min(MAX_COMMENTS) {
            let start = self.shift + at;
            if self.pos < start + 4 {
                self.next_page()?;
            }
            let size = le32(&self.data, at).ok_or(Unported)?;
            // Where PHP has it, the headers of the pages a comment goes on in
            // left out.
            end = start + 4 + size;
            at += 4;
            while self.data.len() - at < size {
                self.next_page()?;
            }
            let comment = self.data.get(at..at + size).unwrap_or_default();
            at += size;
            if cover.is_none() {
                cover = comment_picture(comment, pictures)?;
            }
        }
        Ok(Comments { vendor, cover, end })
    }
}

/// The page getID3 takes the length from: the last to start in the file's
/// last 32 KiB, or the one before it where that is WhatsApp's empty page of
/// no granule.
fn last_page(b: &[u8]) -> Result<Option<Page>, Unported> {
    let from = b.len().saturating_sub(BUFFER_SIZE);
    let mut tail = b.get(from..).unwrap_or_default();
    let last = |tail: &[u8]| tail.windows(4).rposition(|w| w == b"OggS");
    // PHP finds a mark in the last four bytes at 0, which it takes for none.
    let Some(mut at) = last(tail).filter(|at| at + 4 < tail.len()) else {
        return Ok(None);
    };
    if tail.len() >= 21 && tail.get(tail.len() - 21..tail.len() - 13) == Some(&[0xff; 8]) {
        tail = tail.get(..at).unwrap_or_default();
        at = last(tail).ok_or(Unported)?;
    }
    page_at(b, from + at).map(Some).ok_or(Unported)
}

/// `get_quality_from_nominal_bitrate()` as an encoder option, [`Unported`]
/// for a quality halfway between two tenths.
fn quality(nominal: i64) -> Result<String, Unported> {
    let kbps = nominal as f64 / 1000.0;
    let quality = match nominal {
        ..128_000 => (kbps - 64.0) / 16.0,
        128_000..256_000 => kbps / 32.0,
        256_000..320_000 => (kbps + 256.0) / 64.0,
        _ => (kbps + 1300.0) / 180.0,
    };
    let tenths: f64 = quality * 10.0;
    if (0.499_999..0.500_001).contains(&tenths.fract().abs()) {
        return Err(Unported);
    }
    Ok(format!("-q {}", tenths.round() / 10.0))
}

/// The `encoder_options` of a Vorbis file.
fn vorbis_options(
    encoder: &[u8],
    rates: &Bitrates,
    channels: i64,
    sample_rate: i64,
) -> Result<Option<String>, Unported> {
    let kbps = |rate: i64| (rate as f64 / 1000.0).round();
    // `/^Xiph.Org/`
    if matches!(encoder, [b'X', b'i', b'p', b'h', any, b'O', b'r', b'g', ..] if *any != b'\n') {
        if rates.mode() == "abr" {
            let nominal = rates.nominal.ok_or(Unported)?;
            return Ok(Some(format!("-b {}", kbps(nominal))));
        }
        if channels == 2 && (44_100..=48_000).contains(&sample_rate) {
            return quality(rates.nominal.ok_or(Unported)?).map(Some);
        }
    }
    Ok(rates
        .nominal
        .filter(|&nominal| nominal != 0)
        .map(|nominal| format!("Nominal bitrate: {}kbps", kbps(nominal))))
}

/// The metadata of an Ogg Vorbis or Ogg Opus file as
/// `wp_read_audio_metadata()` keeps it.
pub(super) fn ogg(b: &[u8]) -> Result<Vec<Entry>, Unported> {
    let first = page_at(b, 0)
        .filter(|page| page.number == 0)
        .ok_or(Unported)?;
    let head = b.get(first.header_end..first.end).ok_or(Unported)?;
    let second = page_at(b, first.end)
        .filter(|page| page.number == 1)
        .ok_or(Unported)?;
    let body = b.get(second.header_end..second.end).ok_or(Unported)?;
    let mut audio = Audio::default();
    let (rates, mime, prefix) = if head.get(1..7) == Some(b"vorbis") {
        let rates = vorbis_header(head, &mut audio)?;
        (Some(rates), "application/ogg", b"\x03vorbis".len())
    } else if head.starts_with(b"OpusHead") && body.starts_with(b"OpusTags") {
        let head = head.first_chunk::<16>().ok_or(Unported)?;
        let (version, channels) = (head[8], head[9]);
        if !(1..=15).contains(&version) || channels == 0 {
            return Err(Unported);
        }
        let input = le32(head, 12).unwrap_or_default() as i64;
        audio.set("dataformat", text("opus"));
        audio.set("bitrate_mode", text("vbr"));
        audio.set("lossless", Value::Bool(false));
        audio.set("channels", Value::Int(i64::from(channels)));
        audio.set("sample_rate_input", Value::Int(input));
        audio.set("sample_rate", Value::Int(48_000));
        (None, "audio/ogg; codecs=opus", b"OpusTags".len())
    } else {
        return Err(Unported);
    };
    let whole = |name| audio.number(name).map_or(0, |n| n.float() as i64);
    let (channels, sample_rate) = (whole("channels"), whole("sample_rate"));

    let packet = Packet {
        file: b,
        pos: second.header_end + second.packet,
        page: 1,
        data: body.get(..second.packet).unwrap_or_default().to_vec(),
        shift: second.header_end,
    };
    let comments = packet.comments(prefix, &mut Pictures::default())?;
    let last = last_page(b)?;
    let data_end = last.as_ref().map_or(b.len(), |page| page.start);
    let bytes = data_end.checked_sub(comments.end).ok_or(Unported)?;
    let bits = Num::Int(bytes as i64 * 8);
    let mut bitrate = None;
    if let Some(page) = last {
        // PHP divides by 0 samples, and has a float past the integers.
        if !(1..=1 << 53).contains(&page.granule) {
            return Err(Unported);
        }
        let samples = Num::Int(page.granule as i64);
        bitrate = Some(bits.mul(Num::Int(sample_rate)).div(samples));
    }
    if let Some(rates) = &rates
        && zero(bitrate)
    {
        let given = |rate: Option<i64>| rate.filter(|&rate| rate != 0);
        bitrate = given(rates.nominal).map(Num::Int).or_else(|| {
            let (min, max) = given(rates.min).zip(given(rates.max))?;
            Some(Num::Int(min + max).div(Num::Int(2)))
        });
    }
    let mut seconds = 0.0;
    if let Some(rate) = bitrate.filter(|rate| rate.float() != 0.0) {
        audio.set("bitrate", rate.value());
        seconds = bits.float() / rate.float();
    }
    let vendor = &comments.vendor;
    let encoder = vendor.strip_prefix(b"Encoded with ").unwrap_or(vendor);
    audio.set("encoder", Value::String(encoder.to_vec()));
    if let Some(rates) = &rates
        && let Some(options) = vorbis_options(encoder, rates, channels, sample_rate)?
    {
        audio.set("encoder_options", text(&options));
    }
    audio.set_channel_mode();
    audio.set_compression_ratio();
    let mut entries = audio.0;
    entries.push((key("fileformat"), text("ogg")));
    file_entries(&mut entries, b.len(), Some(mime), seconds);
    append_cover(&mut entries, comments.cover)?;
    Ok(entries)
}

#[cfg(test)]
mod tests;
