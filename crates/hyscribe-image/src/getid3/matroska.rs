// SPDX-License-Identifier: AGPL-3.0-or-later
// Ported from getID3() by James Heinrich (https://www.getid3.org), which offers its
// code under the GNU GPL version 3 among other licences; taken under that one.

//! A WebM or Matroska file as getID3's `audio-video.matroska` module reads
//! it: the EBML header (`DocType`), `Info`, `Tracks`, `Tags` (creation time
//! and `_STATISTICS_TAGS` `BPS`), `Attachments` (cover image) and `Cluster`
//! blocks. Tracks whose audio codec requires another unported module
//! (`A_AC3`, `A_EAC3`, `A_DTS`, `A_MPEG/L2`, `A_MPEG/L3`) or files larger
//! than 1 MiB without a `Duration` element stay [`Unported`]. The elements
//! are read once, in order; tracks and tags, which are kept, have a limit.

use std::collections::BTreeSet;

use hyscribe_phpser::Value;

use super::mp3::{Audio, Num};
use super::{
    Cover, Entry, Rates, append_cover, file_entries, flac, id3, key, ogg, tables, text, wav,
};
use crate::meta::Unported;

/// The most tracks, and the most tags, kept.
const MAX_KEPT: usize = 1000;

/// The deepest nesting read of the elements that nest.
const MAX_DEPTH: usize = 16;

/// The longest file `scanStartEndForClusters()` reads whole.
const CLUSTER_SCAN_LIMIT: usize = 1 << 20;

/// The largest number taken from a file or worked out, exact as a float.
const MAX_NUMBER: f64 = 9_007_199_254_740_992.0;

/// `MATROSKA_DEFAULT_TIMECODESCALE`.
const DEFAULT_TIMECODESCALE: i64 = 1_000_000;

/// Seconds from Unix epoch to 2001-01-01T00:00:00Z (`EBMLdate2unix()`).
const MATROSKA_EPOCH: f64 = 978_307_200.0;

// EBML element IDs with the VINT marker bit stripped (as `EBML2Int()` gives).
const ID_EBML: u64 = 0x0a45_dfa3;
const ID_DOCTYPE: u64 = 0x0282;
const ID_SEGMENT: u64 = 0x0853_8067;
const ID_INFO: u64 = 0x0549_a966;
const ID_TRACKS: u64 = 0x0654_ae6b;
const ID_TAGS: u64 = 0x0254_c367;
const ID_ATTACHMENTS: u64 = 0x0941_a469;
const ID_CLUSTER: u64 = 0x0f43_b675;

const ID_TIMECODESCALE: u64 = 0x0a_d7b1;
const ID_DURATION: u64 = 0x0489;
const ID_DATEUTC: u64 = 0x0461;

const ID_TRACKENTRY: u64 = 0x2e;
const ID_TRACKNUMBER: u64 = 0x57;
const ID_TRACKUID: u64 = 0x33c5;
const ID_TRACKTYPE: u64 = 0x03;
const ID_FLAGDEFAULT: u64 = 0x08;
const ID_CODECID: u64 = 0x06;
const ID_CODECNAME: u64 = 0x05_8688;
const ID_CODECPRIVATE: u64 = 0x23a2;
const ID_LANGUAGE: u64 = 0x02_b59c;
const ID_VIDEO: u64 = 0x60;
const ID_PIXELWIDTH: u64 = 0x30;
const ID_PIXELHEIGHT: u64 = 0x3a;
const ID_AUDIO: u64 = 0x61;
const ID_SAMPLINGFREQUENCY: u64 = 0x35;
const ID_CHANNELS: u64 = 0x1f;
const ID_BITDEPTH: u64 = 0x2264;

const ID_TAG: u64 = 0x3373;
const ID_TARGETS: u64 = 0x23c0;
const ID_TAGTRACKUID: u64 = 0x23c5;
const ID_SIMPLETAG: u64 = 0x27c8;
const ID_TAGNAME: u64 = 0x05a3;
const ID_TAGSTRING: u64 = 0x0487;

const ID_ATTACHEDFILE: u64 = 0x21a7;
const ID_FILEMIMETYPE: u64 = 0x0660;
const ID_FILEDATA: u64 = 0x065c;

/// The elements left out of the metadata whose children PHP reads.
const PASSED_MASTERS: [u64; 13] = [
    0x014d_9b74, // SeekHead
    0x0dbb,      // Seek
    0x2924,      // ChapterTranslate
    0x2d80,      // ContentEncodings
    0x2240,      // ContentEncoding
    0x1034,      // ContentCompression
    0x1035,      // ContentEncryption
    0x0043_a770, // Chapters
    0x05b9,      // EditionEntry
    0x36,        // ChapterAtom
    0x0f,        // ChapterTrack
    0x00,        // ChapterDisplay
    0x1854,      // SilentTracks
];

const ID_CLUSTERTIMECODE: u64 = 0x67;
const ID_CLUSTERBLOCKGROUP: u64 = 0x20;
const ID_CLUSTERBLOCK: u64 = 0x21;
const ID_CLUSTERSIMPLEBLOCK: u64 = 0x23;

/// `getid3_matroska::CodecIDtoCommonName()`.
const CODEC_NAMES: &[(&[u8], &str)] = &[
    (b"A_AAC", "aac"),
    (b"A_AAC/MPEG2/LC", "aac"),
    (b"A_AC3", "ac3"),
    (b"A_EAC3", "eac3"),
    (b"A_DTS", "dts"),
    (b"A_FLAC", "flac"),
    (b"A_MPEG/L1", "mp1"),
    (b"A_MPEG/L2", "mp2"),
    (b"A_MPEG/L3", "mp3"),
    (b"A_PCM/INT/LIT", "pcm"),
    (b"A_PCM/INT/BIG", "pcm"),
    (b"A_QUICKTIME/QDMC", "quicktime"),
    (b"A_QUICKTIME/QDM2", "quicktime"),
    (b"A_VORBIS", "vorbis"),
    (b"V_MPEG1", "mpeg"),
    (b"V_THEORA", "theora"),
    (b"V_REAL/RV40", "real"),
    (b"V_REAL/RV10", "real"),
    (b"V_REAL/RV20", "real"),
    (b"V_REAL/RV30", "real"),
    (b"V_QUICKTIME", "quicktime"),
    (b"V_MPEG4/ISO/AP", "mpeg4"),
    (b"V_MPEG4/ISO/ASP", "mpeg4"),
    (b"V_MPEG4/ISO/AVC", "h264"),
    (b"V_MPEG4/ISO/SP", "mpeg4"),
    (b"V_VP8", "vp8"),
    (b"V_MS/VFW/FOURCC", "vcm"),
    (b"A_MS/ACM", "acm"),
];

fn codec_common_name(codec_id: &[u8]) -> &[u8] {
    CODEC_NAMES
        .iter()
        .find_map(|&(id, name)| (id == codec_id).then_some(name.as_bytes()))
        .unwrap_or(codec_id)
}

/// `getid3_lib::trimNullByte()`.
fn trim_null(data: &[u8]) -> &[u8] {
    let start = data.iter().position(|&b| b != 0).unwrap_or(data.len());
    let end = data
        .iter()
        .rposition(|&b| b != 0)
        .map_or(start, |at| at + 1);
    data.get(start..end).unwrap_or_default()
}

/// Unsigned big-endian integer of 1 to 8 bytes fitting in `i64`.
fn be_uint(data: &[u8]) -> Result<i64, Unported> {
    if data.is_empty() || data.len() > 8 {
        return Err(Unported);
    }
    let val = data
        .iter()
        .fold(0u64, |acc, &byte| (acc << 8) + u64::from(byte));
    i64::try_from(val).map_err(|_| Unported)
}

/// `getid3_lib::BigEndian2Float()` for 4 or 8 bytes.
fn be_float(data: &[u8]) -> Result<f64, Unported> {
    let val = match data {
        [a, b, c, d] => f64::from(f32::from_be_bytes([*a, *b, *c, *d])),
        [a, b, c, d, e, f, g, h] => f64::from_be_bytes([*a, *b, *c, *d, *e, *f, *g, *h]),
        _ => return Err(Unported),
    };
    val.is_finite().then_some(val).ok_or(Unported)
}

/// `strtotime()` for Matroska's `creation_time` tag, accepting fractional
/// seconds up to microseconds as FFmpeg writes them.
fn parse_creation_time(raw: &[u8]) -> Result<i64, Unported> {
    let text = std::str::from_utf8(raw).map_err(|_| Unported)?;
    if let Some(ts) = hyscribe_render::date::strtotime(text) {
        return Ok(ts);
    }
    if let (Some(head), Some(rest)) = (text.get(..19), text.get(19..))
        && let Some(after) = rest.strip_prefix('.')
    {
        let tail = after.trim_start_matches(|c: char| c.is_ascii_digit());
        let digits = after.len() - tail.len();
        if (1..=6).contains(&digits) {
            let clean = format!("{head}{tail}");
            if let Some(ts) = hyscribe_render::date::strtotime(&clean) {
                return Ok(ts);
            }
        }
    }
    Err(Unported)
}

/// One EBML element header.
struct Elem {
    id: u64,
    end: usize,
}

/// Bounded EBML byte cursor.
struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(b: &'a [u8]) -> Self {
        Self { b, at: 0 }
    }

    /// Reads an EBML variable-length integer with its leading marker bit
    /// cleared (`readEBMLint()` + `EBML2Int()`).
    fn read_vint(&mut self) -> Result<u64, Unported> {
        let first = *self.b.get(self.at).ok_or(Unported)?;
        if first == 0 {
            return Err(Unported);
        }
        let zeros = first.leading_zeros() as usize;
        let len = zeros + 1;
        let slice = self.b.get(self.at..self.at + len).ok_or(Unported)?;
        self.at += len;
        let mask = 0x7fu8 >> zeros;
        let mut val = u64::from(first & mask);
        for &byte in slice.get(1..).unwrap_or_default() {
            val = (val << 8) + u64::from(byte);
        }
        Ok(val)
    }

    /// Reads the next EBML element inside `parent_end`, or `None` at the end.
    fn next_elem(&mut self, parent_end: usize) -> Result<Option<Elem>, Unported> {
        if self.at >= parent_end || self.at >= self.b.len() {
            return Ok(None);
        }
        let id = self.read_vint()?;
        let len = usize::try_from(self.read_vint()?).unwrap_or(usize::MAX);
        let end = self.at.saturating_add(len);
        Ok(Some(Elem { id, end }))
    }

    /// Reads a leaf element's payload slice up to `end`.
    fn data(&mut self, end: usize) -> Result<&'a [u8], Unported> {
        let slice = self.b.get(self.at..end).ok_or(Unported)?;
        self.at = end;
        Ok(slice)
    }

    /// Passes over an element, [`Unported`] where PHP reads children in it
    /// that do not end with it, as it goes on from where they end.
    fn pass(&mut self, elem: &Elem, depth: usize) -> Result<(), Unported> {
        if PASSED_MASTERS.contains(&elem.id) {
            if depth > MAX_DEPTH {
                return Err(Unported);
            }
            while let Some(child) = self.next_elem(elem.end)? {
                if child.end > elem.end {
                    return Err(Unported);
                }
                self.pass(&child, depth + 1)?;
            }
        }
        self.at = elem.end;
        Ok(())
    }

    fn uint(&mut self, end: usize) -> Result<i64, Unported> {
        be_uint(self.data(end)?)
    }

    fn float(&mut self, end: usize) -> Result<f64, Unported> {
        be_float(self.data(end)?)
    }
}

/// One `Info` element.
#[derive(Default)]
struct Info {
    timecode_scale: Option<i64>,
    duration: Option<f64>,
    date_utc_unix: Option<i64>,
}

/// One `TrackEntry` element.
struct Track<'a> {
    number: u64,
    uid: Option<&'a [u8]>,
    kind: i64,
    default: bool,
    codec_id: &'a [u8],
    codec_name: Option<&'a [u8]>,
    codec_private: Option<&'a [u8]>,
    language: &'a [u8],
    pixel_width: i64,
    pixel_height: i64,
    sampling_frequency: f64,
    channels: i64,
    bit_depth: Option<i64>,
}

impl Default for Track<'_> {
    fn default() -> Self {
        Self {
            number: 0,
            uid: None,
            kind: 0,
            default: true,
            codec_id: b"",
            codec_name: None,
            codec_private: None,
            language: b"eng",
            pixel_width: 0,
            pixel_height: 0,
            sampling_frequency: 8000.0,
            channels: 1,
            bit_depth: None,
        }
    }
}

/// One `Tag` element inside `Tags`.
#[derive(Default)]
struct Tag<'a> {
    track_uid: Option<&'a [u8]>,
    bps: Option<&'a [u8]>,
    /// The first `creation_time` in it.
    created: Option<&'a [u8]>,
}

/// One `SimpleTag` element.
struct SimpleTag<'a> {
    name: &'a [u8],
    value: Option<&'a [u8]>,
    /// The first `creation_time`, its own or of those in it.
    created: Option<&'a [u8]>,
}

/// What is kept of a file's elements.
#[derive(Default)]
struct Container<'a> {
    doctype: Option<&'static str>,
    info: Option<Info>,
    tracks: Vec<Track<'a>>,
    tags: Vec<Tag<'a>>,
    cover: Option<Cover>,
    /// The numbers of the tracks with a block.
    blocks: BTreeSet<u64>,
    /// The first and the last cluster's time.
    times: Option<(i64, i64)>,
}

impl<'a> Reader<'a> {
    fn ebml_header(&mut self, end: usize) -> Result<Option<&'static str>, Unported> {
        let mut doctype = None;
        while let Some(elem) = self.next_elem(end)? {
            if elem.id == ID_DOCTYPE {
                doctype = match trim_null(self.data(elem.end)?) {
                    b"webm" => Some("webm"),
                    b"matroska" => Some("matroska"),
                    _ => return Err(Unported),
                };
            } else {
                self.at = elem.end;
            }
        }
        Ok(doctype)
    }

    fn info(&mut self, end: usize) -> Result<Info, Unported> {
        let mut info = Info::default();
        while let Some(elem) = self.next_elem(end)? {
            match elem.id {
                ID_TIMECODESCALE => info.timecode_scale = Some(self.uint(elem.end)?),
                ID_DURATION => info.duration = Some(self.float(elem.end)?),
                ID_DATEUTC => {
                    let ns = self.uint(elem.end)?;
                    let unix = ((ns as f64 / 1_000_000_000.0) + MATROSKA_EPOCH).round();
                    info.date_utc_unix = Some(unix as i64);
                }
                _ => self.pass(&elem, 0)?,
            }
        }
        Ok(info)
    }

    fn track(&mut self, end: usize) -> Result<Track<'a>, Unported> {
        let mut track = Track::default();
        while let Some(elem) = self.next_elem(end)? {
            match elem.id {
                ID_TRACKNUMBER => track.number = self.uint(elem.end)? as u64,
                ID_TRACKUID => {
                    let uid = self.data(elem.end)?;
                    track.uid = Some(uid).filter(|uid| uid.len() <= 8);
                    track.uid.ok_or(Unported)?;
                }
                ID_TRACKTYPE => track.kind = self.uint(elem.end)?,
                ID_FLAGDEFAULT => track.default = self.uint(elem.end)? != 0,
                ID_CODECID => track.codec_id = trim_null(self.data(elem.end)?),
                ID_CODECNAME => track.codec_name = Some(trim_null(self.data(elem.end)?)),
                ID_CODECPRIVATE => track.codec_private = Some(self.data(elem.end)?),
                ID_LANGUAGE => track.language = trim_null(self.data(elem.end)?),
                ID_VIDEO => {
                    while let Some(sub) = self.next_elem(elem.end)? {
                        match sub.id {
                            ID_PIXELWIDTH => track.pixel_width = self.uint(sub.end)?,
                            ID_PIXELHEIGHT => track.pixel_height = self.uint(sub.end)?,
                            _ => self.at = sub.end,
                        }
                    }
                }
                ID_AUDIO => {
                    while let Some(sub) = self.next_elem(elem.end)? {
                        match sub.id {
                            ID_SAMPLINGFREQUENCY => {
                                track.sampling_frequency = self.float(sub.end)?
                            }
                            ID_CHANNELS => track.channels = self.uint(sub.end)?,
                            ID_BITDEPTH => track.bit_depth = Some(self.uint(sub.end)?),
                            _ => self.at = sub.end,
                        }
                    }
                }
                _ => self.pass(&elem, 0)?,
            }
        }
        Ok(track)
    }

    fn simple_tag(&mut self, end: usize, depth: usize) -> Result<SimpleTag<'a>, Unported> {
        if depth > MAX_DEPTH {
            return Err(Unported);
        }
        let mut tag = SimpleTag {
            name: b"",
            value: None,
            created: None,
        };
        while let Some(elem) = self.next_elem(end)? {
            match elem.id {
                ID_TAGNAME => tag.name = self.data(elem.end)?,
                ID_TAGSTRING => tag.value = Some(self.data(elem.end)?),
                ID_SIMPLETAG => {
                    let inner = self.simple_tag(elem.end, depth + 1)?;
                    tag.created = tag.created.or(inner.created);
                }
                _ => self.at = elem.end,
            }
        }
        if let Some(value) = tag.value.filter(|value| !id3::empty(value)) {
            // Its text would come before the attached pictures.
            if id3::trim(tag.name).eq_ignore_ascii_case(b"picture") {
                return Err(Unported);
            }
            if tag.name.eq_ignore_ascii_case(b"creation_time") {
                tag.created = Some(value);
            }
        }
        Ok(tag)
    }

    fn tag(&mut self, end: usize) -> Result<Tag<'a>, Unported> {
        let mut tag = Tag::default();
        while let Some(elem) = self.next_elem(end)? {
            match elem.id {
                ID_TARGETS => {
                    tag.track_uid = None;
                    while let Some(target) = self.next_elem(elem.end)? {
                        if target.id == ID_TAGTRACKUID {
                            let uid = self.data(target.end)?;
                            tag.track_uid.get_or_insert(uid);
                        } else {
                            self.at = target.end;
                        }
                    }
                }
                ID_SIMPLETAG => {
                    let simple = self.simple_tag(elem.end, 0)?;
                    if simple.name == b"BPS" {
                        tag.bps = simple.value.or(tag.bps);
                    }
                    tag.created = tag.created.or(simple.created);
                }
                _ => self.at = elem.end,
            }
        }
        Ok(tag)
    }

    /// The picture an `AttachedFile` adds to `comments['picture']`.
    fn attached_picture(&mut self, end: usize) -> Result<Option<Cover>, Unported> {
        let (mut mime, mut data): (&[u8], &[u8]) = (b"", b"");
        while let Some(elem) = self.next_elem(end)? {
            match elem.id {
                ID_FILEMIMETYPE => mime = self.data(elem.end)?,
                ID_FILEDATA => data = self.data(elem.end)?,
                _ => self.at = elem.end,
            }
        }
        let picture = mime.starts_with(b"image/") && !id3::empty(data);
        Ok(picture.then(|| Cover {
            data: data.to_vec(),
            mime: mime.to_vec(),
        }))
    }

    /// `HandleEMBLClusterBlock()`, for the track's number alone.
    fn block(&mut self, end: usize) -> Result<u64, Unported> {
        let track = self.read_vint()?;
        let flags = self.byte(2)?;
        let lacing = (flags & 0x06) >> 1;
        if lacing > 0 {
            for _ in 0..self.byte(0)? {
                match lacing {
                    1 => while self.byte(0)? == 255 {},
                    3 => {
                        self.read_vint()?;
                    }
                    _ => {}
                }
            }
        }
        if self.at > end {
            return Err(Unported);
        }
        self.at = end;
        Ok(track)
    }

    /// The byte after `skipped` others.
    fn byte(&mut self, skipped: usize) -> Result<u8, Unported> {
        let byte = self.b.get(self.at + skipped).copied().ok_or(Unported)?;
        self.at += skipped + 1;
        Ok(byte)
    }

    fn cluster(&mut self, end: usize, container: &mut Container<'a>) -> Result<(), Unported> {
        while let Some(elem) = self.next_elem(end)? {
            match elem.id {
                ID_CLUSTERTIMECODE => {
                    let time = self.uint(elem.end)?;
                    let (first, last) = container.times.unwrap_or((time, time));
                    container.times = Some((first.min(time), last.max(time)));
                }
                ID_CLUSTERBLOCKGROUP => {
                    while let Some(sub) = self.next_elem(elem.end)? {
                        if sub.id == ID_CLUSTERBLOCK {
                            container.blocks.insert(self.block(sub.end)?);
                        }
                        self.at = sub.end;
                    }
                }
                ID_CLUSTERSIMPLEBLOCK => {
                    container.blocks.insert(self.block(elem.end)?);
                }
                _ => self.pass(&elem, 0)?,
            }
            self.at = elem.end;
        }
        Ok(())
    }

    /// The elements of a `Segment`; whether PHP stops before its end.
    fn segment(&mut self, end: usize, c: &mut Container<'a>) -> Result<bool, Unported> {
        while let Some(elem) = self.next_elem(end)? {
            match elem.id {
                ID_INFO => {
                    let info = self.info(elem.end)?;
                    // PHP works with parts of each of two.
                    if c.info.replace(info).is_some() {
                        return Err(Unported);
                    }
                }
                ID_TRACKS => {
                    // PHP keeps the tracks of the last alone.
                    c.tracks.clear();
                    while let Some(sub) = self.next_elem(elem.end)? {
                        if sub.id != ID_TRACKENTRY {
                            self.at = sub.end;
                            continue;
                        }
                        c.tracks.push(self.track(sub.end)?);
                        if c.tracks.len() > MAX_KEPT {
                            return Err(Unported);
                        }
                    }
                }
                ID_TAGS => {
                    c.tags.clear();
                    while let Some(sub) = self.next_elem(elem.end)? {
                        if sub.id != ID_TAG {
                            self.at = sub.end;
                            continue;
                        }
                        c.tags.push(self.tag(sub.end)?);
                        if c.tags.len() > MAX_KEPT {
                            return Err(Unported);
                        }
                    }
                }
                ID_ATTACHMENTS => {
                    while let Some(sub) = self.next_elem(elem.end)? {
                        if sub.id == ID_ATTACHEDFILE {
                            let picture = self.attached_picture(sub.end)?;
                            c.cover = c.cover.take().or(picture);
                        } else {
                            self.at = sub.end;
                        }
                    }
                }
                ID_CLUSTER => {
                    self.cluster(elem.end, c)?;
                    // PHP cannot count the blocks of none.
                    let known = c.info.is_some() && !c.tracks.is_empty();
                    if known && c.blocks.is_empty() {
                        return Err(Unported);
                    }
                    if c.info.as_ref().is_some_and(|info| info.duration.is_some()) {
                        if known && c.blocks.len() == c.tracks.len() {
                            return Ok(true);
                        }
                    } else if self.b.len() > CLUSTER_SCAN_LIMIT {
                        return Err(Unported);
                    }
                }
                _ => self.pass(&elem, 0)?,
            }
        }
        Ok(false)
    }

    fn parse(&mut self) -> Result<Container<'a>, Unported> {
        let mut c = Container::default();
        while let Some(top) = self.next_elem(self.b.len())? {
            match top.id {
                ID_EBML if c.doctype.is_some() => return Err(Unported),
                ID_EBML => c.doctype = self.ebml_header(top.end)?,
                ID_SEGMENT => {
                    if self.segment(top.end, &mut c)? {
                        break;
                    }
                }
                _ => self.at = top.end,
            }
        }
        Ok(c)
    }
}

/// One of `$info['video']['streams']` or `$info['audio']['streams']`.
struct Stream<'a, T> {
    uid: &'a [u8],
    default: bool,
    of: T,
}

/// Adds the stream of a track, or puts it in the place of its `TrackUID`'s.
fn put<'a, T>(streams: &mut Vec<Stream<'a, T>>, stream: Stream<'a, T>) {
    match streams.iter_mut().find(|have| have.uid == stream.uid) {
        Some(have) => *have = stream,
        None => streams.push(stream),
    }
}

/// `getDefaultStreamInfo()`: the last default stream, else the first.
fn default_stream<T: Clone>(streams: &[Stream<'_, T>]) -> Option<T> {
    let default = streams.iter().rev().find(|stream| stream.default);
    default.or(streams.first()).map(|stream| stream.of.clone())
}

/// The bitrates the `BPS` tags of mkvmerge's `_STATISTICS_TAGS` give the
/// `streams` that are not `rated`, added up.
fn stated_bitrate<T>(
    streams: &[Stream<'_, T>],
    tags: &[Tag<'_>],
    rated: fn(&T) -> bool,
) -> Result<Option<Num>, Unported> {
    let mut sum = None;
    for stream in streams {
        // The last tag of a track wins.
        let bps = tags
            .iter()
            .rev()
            .filter(|tag| tag.track_uid == Some(stream.uid) && !stream.uid.is_empty())
            .find_map(|tag| tag.bps)
            .filter(|bps| !id3::empty(bps));
        if let Some(bps) = bps.filter(|_| !rated(&stream.of)) {
            let bps = Value::String(bps.to_vec()).to_int();
            if !(0..=1 << 40).contains(&bps) {
                return Err(Unported);
            }
            sum = Some(sum.unwrap_or(Num::Int(0)).add(Num::Int(bps)));
        }
    }
    Ok(sum)
}

/// A video stream's array.
#[derive(Clone, Copy)]
struct Video<'a> {
    dataformat: &'a [u8],
    width: i64,
    height: i64,
    codec: Option<&'a [u8]>,
}

impl<'a> Track<'a> {
    fn video(&self) -> Result<Video<'a>, Unported> {
        let mut codec = self.codec_name;
        if self.codec_id == b"V_MS/VFW/FOURCC" {
            let header = self.codec_private.unwrap_or_default();
            let fourcc = header.get(16..20).ok_or(Unported)?;
            codec = Some(tables::fourcc_lookup(fourcc).as_bytes());
        }
        Ok(Video {
            dataformat: codec_common_name(self.codec_id),
            width: self.pixel_width,
            height: self.pixel_height,
            codec,
        })
    }

    /// The track's audio stream, `started` where a block of it is read.
    fn audio(&self, started: bool) -> Result<Audio, Unported> {
        let mut audio = Audio::default();
        let dataformat = codec_common_name(self.codec_id).to_vec();
        audio.set("dataformat", Value::String(dataformat));
        let rate = Num::Float(self.sampling_frequency);
        audio.set("sample_rate", rate.value());
        audio.set("channels", Value::Int(self.channels));
        audio.set("language", Value::String(self.language.to_vec()));
        if let Some(depth) = self.bit_depth {
            audio.set("bits_per_sample", Value::Int(depth));
        }
        if let Some(name) = self.codec_name {
            audio.set("codec", Value::String(name.to_vec()));
        }
        match (self.codec_id, self.codec_private) {
            (b"A_PCM/INT/LIT" | b"A_PCM/INT/BIG", _) => {
                let depth = self.bit_depth.ok_or(Unported)?;
                let bitrate = rate.mul(Num::Int(self.channels)).mul(Num::Int(depth));
                audio.set("bitrate", bitrate.value());
            }
            // PHP cannot search in no bytes.
            (b"A_VORBIS", Some(b"")) => return Err(Unported),
            (b"A_VORBIS", Some(private)) => {
                // The byte before the name starts the header.
                let header = private.windows(7).position(|w| w.ends_with(b"vorbis"));
                if let Some(at) = header {
                    let header = private.get(at..).unwrap_or_default();
                    let rates = ogg::vorbis_header(header, &mut audio)?;
                    if let Some(nominal) = rates.nominal.filter(|&nominal| nominal != 0) {
                        audio.set("bitrate", Value::Int(nominal));
                    }
                }
            }
            (b"A_FLAC", Some(private)) if started => {
                for entry in flac::matroska_flac(private)?.0 {
                    audio.put(entry);
                }
            }
            (b"A_MS/ACM", private) => {
                let format = private.filter(|format| format.len() >= 16);
                for (name, value) in wav::wave_format(format.ok_or(Unported)?) {
                    audio.set(name, value);
                }
            }
            (b"A_AC3" | b"A_EAC3" | b"A_DTS" | b"A_MPEG/L3" | b"A_MPEG/L2", _) if started => {
                return Err(Unported);
            }
            _ => {}
        }
        Ok(audio)
    }
}

/// `playtimeFromMetadata()`, else `calculatePlaytimeFromClusters()`.
fn playtime(c: &Container<'_>) -> Result<f64, Unported> {
    let info = c.info.as_ref();
    let scale = info
        .and_then(|info| info.timecode_scale)
        .unwrap_or(DEFAULT_TIMECODESCALE);
    let unit = scale as f64 / 1_000_000_000.0;
    let seconds = match (info.and_then(|info| info.duration), c.times) {
        (Some(duration), _) => duration * unit,
        // PHP has an integer here.
        (None, Some(_)) if scale % 1_000_000_000 == 0 => return Err(Unported),
        (None, Some((first, last))) => (last - first) as f64 * unit,
        (None, None) => 0.0,
    };
    if seconds < 0.0 {
        return Err(Unported);
    }
    Ok(seconds)
}

/// What both readings take from a file.
struct Analyzed<'a> {
    fileformat: &'static str,
    mime: Option<&'static str>,
    seconds: f64,
    video: Option<Video<'a>>,
    video_bitrate: f64,
    audio: Audio,
    created: Option<i64>,
    cover: Option<Cover>,
}

fn analyze(b: &[u8]) -> Result<Analyzed<'_>, Unported> {
    let c = Reader::new(b).parse()?;
    let fileformat = c.doctype.ok_or(Unported)?;
    let mut videos = Vec::new();
    let mut audios = Vec::new();
    for track in &c.tracks {
        let (uid, default) = (track.uid.unwrap_or_default(), track.default);
        match track.kind {
            // PHP drops a stream without an id.
            _ if track.uid.is_none() => {}
            1 => {
                let of = track.video()?;
                put(&mut videos, Stream { uid, default, of });
            }
            2 => {
                let of = track.audio(c.blocks.contains(&track.number))?;
                put(&mut audios, Stream { uid, default, of });
            }
            _ => {}
        }
    }
    let mime = match (fileformat, videos.is_empty(), audios.is_empty()) {
        (_, true, true) => None,
        ("webm", false, _) => Some("video/webm"),
        ("webm", true, _) => Some("audio/webm"),
        (_, false, _) => Some("video/x-matroska"),
        (_, true, _) => Some("audio/x-matroska"),
    };

    let video = default_stream(&videos);
    let mut audio = default_stream(&audios).unwrap_or_default();
    let rated = |audio: &Audio| audio.number("bitrate").is_some();
    if let Some(stated) = stated_bitrate(&audios, &c.tags, rated)? {
        let bitrate = audio.number("bitrate").unwrap_or(Num::Int(0)).add(stated);
        audio.set("bitrate", bitrate.value());
    }
    let mut rates = Rates {
        named: video.is_some_and(|video| !id3::empty(video.dataformat)),
        wide: video.is_some_and(|video| video.width != 0),
        video: stated_bitrate(&videos, &c.tags, |_| false)?,
        total: None,
        seconds: Some(Num::Float(playtime(&c)?)),
    };
    rates.work_out(&mut audio, Num::Int(b.len() as i64 * 8));
    let seconds = rates.seconds.map_or(0.0, Num::float);
    let video_bitrate = rates.video.map_or(0.0, Num::float);
    if [seconds, video_bitrate]
        .iter()
        .any(|n| n.abs() > MAX_NUMBER)
    {
        return Err(Unported);
    }

    let created = match c.tags.iter().find_map(|tag| tag.created) {
        Some(time) => Some(parse_creation_time(time)?),
        None => c.info.and_then(|info| info.date_utc_unix),
    };
    Ok(Analyzed {
        fileformat,
        mime,
        seconds,
        video,
        video_bitrate,
        audio,
        created,
        cover: c.cover,
    })
}

/// The entries both readings end with.
fn last_entries(
    entries: &mut Vec<Entry>,
    created: Option<i64>,
    cover: Option<Cover>,
) -> Result<(), Unported> {
    entries.extend(created.map(|time| (key("created_timestamp"), Value::Int(time))));
    append_cover(entries, cover)
}

/// `wp_read_video_metadata()` of a WebM or Matroska file.
pub(super) fn video(b: &[u8]) -> Result<Vec<Entry>, Unported> {
    let read = analyze(b)?;
    let mut entries = Vec::new();
    if read.video_bitrate != 0.0 {
        let bitrate = Value::Int(read.video_bitrate as i64);
        entries.push((key("bitrate"), bitrate));
    }
    file_entries(&mut entries, b.len(), read.mime, read.seconds);
    let fileformat = (key("fileformat"), text(read.fileformat));
    if let Some(video) = read.video {
        let codec = video.codec.unwrap_or_default();
        let given = [
            (key("width"), Value::Int(video.width)),
            (key("height"), Value::Int(video.height)),
            fileformat,
            (key("dataformat"), Value::String(video.dataformat.to_vec())),
            (key("codec"), Value::String(codec.to_vec())),
        ];
        entries.extend(given.into_iter().filter(|(_, value)| !value.is_empty()));
    } else {
        entries.push(fileformat);
    }
    if !read.audio.0.is_empty() {
        entries.push((key("audio"), Value::Array(read.audio.0)));
    }
    last_entries(&mut entries, read.created, read.cover)?;
    Ok(entries)
}

/// `wp_read_audio_metadata()` of a WebM or Matroska file.
pub(super) fn audio(b: &[u8]) -> Result<Vec<Entry>, Unported> {
    let read = analyze(b)?;
    let mut entries = read.audio.0;
    entries.push((key("fileformat"), text(read.fileformat)));
    file_entries(&mut entries, b.len(), read.mime, read.seconds);
    last_entries(&mut entries, read.created, read.cover)?;
    Ok(entries)
}

#[cfg(test)]
mod tests;
