// SPDX-License-Identifier: AGPL-3.0-or-later

use miniz_oxide::deflate::compress_to_vec_zlib;
use miniz_oxide::inflate::decompress_to_vec_zlib;

use super::*;

/// Bits written from the low bit of each byte, codes from their high bit.
#[derive(Clone, Default)]
struct Writer {
    out: Vec<u8>,
    bits: u32,
    count: u32,
}

impl Writer {
    fn put(&mut self, value: u32, n: u32) -> &mut Self {
        self.bits |= value << self.count;
        self.count += n;
        while self.count >= 8 {
            self.out.push(self.bits as u8);
            self.bits >>= 8;
            self.count -= 8;
        }
        self
    }

    fn code(&mut self, value: u32, n: u32) -> &mut Self {
        for i in (0..n).rev() {
            self.put((value >> i) & 1, 1);
        }
        self
    }

    fn done(&mut self) -> Vec<u8> {
        if self.count > 0 {
            self.out.push(self.bits as u8);
        }
        std::mem::take(&mut self.out)
    }
}

/// A zlib stream of `blocks`, its sum that of `data`.
fn stream(blocks: &[u8], data: &[u8]) -> Vec<u8> {
    [&[0x78, 0x9c][..], blocks, &adler32(data).to_be_bytes()].concat()
}

const LIMIT: usize = 1 << 20;

fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    gzuncompress(data, LIMIT).unwrap()
}

/// The fixed code of a literal byte, in eight or nine bits.
fn literal(w: &mut Writer, byte: u8) {
    match byte {
        0..=143 => w.code(0x30 + u32::from(byte), 8),
        _ => w.code(0x190 + u32::from(byte) - 144, 9),
    };
}

/// A fixed block, last, of `body` between its header and its end.
fn fixed_block(body: impl FnOnce(&mut Writer)) -> Vec<u8> {
    let mut w = Writer::default();
    w.put(1, 1).put(1, 2);
    body(&mut w);
    w.code(0, 7);
    w.done()
}

/// What any zlib writer makes, at every level, reads back.
#[test]
fn reads_what_zlib_writes() {
    let text: Vec<u8> = (0..20_000u32).map(|n| (n * n % 251) as u8).collect();
    let runs = [&b"abcabcabcabc"[..], &[0; 3000], &text].concat();
    for data in [&b""[..], b"0", b"a", &text, &runs] {
        for level in [0, 1, 6, 10] {
            let compressed = compress_to_vec_zlib(data, level);
            assert_eq!(inflate(&compressed).as_deref(), Some(data), "{level}");
        }
    }
}

/// Where the stream would pass the limit it is left, by a literal, a
/// stored byte or a copy.
#[test]
fn leaves_output_past_the_limit() {
    let data = vec![7u8; 1000];
    for level in [0, 1, 9] {
        let compressed = compress_to_vec_zlib(&data, level);
        assert_eq!(gzuncompress(&compressed, 999), Err(Unported));
        assert_eq!(gzuncompress(&compressed, 1000), Ok(Some(data.clone())));
    }
    let one = stream(&fixed_block(|w| literal(w, b'x')), b"x");
    assert_eq!(gzuncompress(&one, 0), Err(Unported));
}

/// The header must check, name deflate with a window zlib takes and ask
/// for no dictionary; the sum must match; the closing zero byte PHP passes
/// may end the stream, and what follows it is ignored.
#[test]
fn checks_the_header_and_the_sum() {
    let good = compress_to_vec_zlib(b"hello", 6);
    for (method, flags) in [(0x78, 0x9d), (0x79, 0x18), (0x88, 0x1c), (0x78, 0x20)] {
        let bad = [&[method, flags][..], &good[2..]].concat();
        assert_eq!(inflate(&bad), None, "{method:x} {flags:x}");
    }
    assert_eq!(inflate(&[0x08, 0x1d, 0x03, 0x00, 0, 0, 0, 1]), Some(vec![]));
    assert_eq!(inflate(&[]), None);
    assert_eq!(inflate(&[0x78]), None);
    let mut wrong = good.clone();
    *wrong.last_mut().unwrap() ^= 1;
    assert_eq!(inflate(&wrong), None);
    assert_eq!(inflate(&good[..good.len() - 2]), None);
    let trailing = [&good[..], b"anything"].concat();
    assert_eq!(inflate(&trailing).as_deref(), Some(&b"hello"[..]));
    // A sum ending in a zero byte, which the closing byte stands for.
    let data = (0..)
        .map(|n: u32| n.to_be_bytes())
        .find(|d| adler32(d) & 0xff == 0)
        .unwrap();
    let ended = compress_to_vec_zlib(&data, 6);
    assert_eq!(
        inflate(&ended[..ended.len() - 1]).as_deref(),
        Some(&data[..])
    );
    assert_eq!(inflate(&ended[..ended.len() - 2]), None);
}

/// Blocks: stored with its complement, fixed, more than one, and no other
/// type; a stream cut anywhere fails.
#[test]
fn reads_blocks_and_fails_cut_ones() {
    let stored = |length: u16, not: u16, body: &[u8]| {
        let mut w = Writer::default();
        w.put(1, 1).put(0, 2);
        [
            &w.done()[..],
            &length.to_le_bytes(),
            &not.to_le_bytes(),
            body,
        ]
        .concat()
    };
    assert_eq!(
        inflate(&stream(&stored(2, !2, b"ab"), b"ab")).as_deref(),
        Some(&b"ab"[..])
    );
    assert_eq!(inflate(&stream(&stored(2, 2, b"ab"), b"ab")), None);
    assert_eq!(
        inflate(&[&[0x78, 0x9c][..], &stored(9, !9, b"ab")].concat()),
        None
    );
    assert_eq!(inflate(&[0x78, 0x9c, 0x01, 0x05]), None);
    // A stored block not last, then a fixed one.
    let mut w = Writer::default();
    w.put(0, 1).put(0, 2);
    let mut two = [&w.done()[..], &[1, 0, 0xfe, 0xff, b'a']].concat();
    two.extend(fixed_block(|w| literal(w, b'b')));
    assert_eq!(inflate(&stream(&two, b"ab")).as_deref(), Some(&b"ab"[..]));
    let mut w = Writer::default();
    w.put(1, 1).put(3, 2);
    assert_eq!(inflate(&stream(&w.done(), b"")), None);
    let whole = compress_to_vec_zlib(&b"some text, some text, ".repeat(40), 9);
    for cut in 0..whole.len() - 1 {
        assert_eq!(inflate(&whole[..cut]), None, "{cut}");
    }
}

/// The fixed code's lengths and distances, and what is not one: symbols
/// 286 and 287, distances 30 and 31, a distance before the output.
#[test]
fn reads_fixed_codes_and_refuses_their_holes() {
    // "ab", then a copy of four at distance two (length symbol 258,
    // distance symbol 1), then a copy of 258 (symbol 285) at distance 1.
    let block = fixed_block(|w| {
        literal(w, b'a');
        literal(w, 0xff);
        w.code(2, 7).code(1, 5);
        w.code(0xc5, 8).code(0, 5);
    });
    let mut data = b"a\xffa\xffa\xff".to_vec();
    data.extend([0xff; 258]);
    assert_eq!(inflate(&stream(&block, &data)), Some(data));
    // Extra bits: symbol 265 (11 + 1 bit) at distance symbol 4 (5 + 1 bit).
    let extra = fixed_block(|w| {
        for byte in b"abcdef" {
            literal(w, *byte);
        }
        w.code(9, 7).put(1, 1).code(4, 5).put(1, 1);
    });
    let data = b"abcdefabcdefabcdef".to_vec();
    assert_eq!(inflate(&stream(&extra, &data)), Some(data));
    for (symbol, bits) in [(0xc6, 8), (0xc7, 8)] {
        let block = fixed_block(|w| {
            w.code(symbol, bits);
        });
        assert_eq!(inflate(&stream(&block, b"")), None, "{symbol}");
    }
    for distance in [30, 31] {
        let block = fixed_block(|w| {
            literal(w, b'a');
            w.code(1, 7).code(distance, 5);
        });
        assert_eq!(inflate(&stream(&block, b"aaaa")), None, "{distance}");
    }
    let before = fixed_block(|w| {
        literal(w, b'a');
        w.code(1, 7).code(1, 5);
    });
    assert_eq!(inflate(&stream(&before, b"aaaa")), None);
}

/// A dynamic block's header: `counts` (literals less 257, distances less
/// one, code lengths less four), then the code length code's lengths in
/// their order.
fn header(w: &mut Writer, counts: (u32, u32, u32), code_lengths: &[u32]) {
    w.put(1, 1)
        .put(2, 2)
        .put(counts.0, 5)
        .put(counts.1, 5)
        .put(counts.2, 4);
    for &length in code_lengths {
        w.put(length, 3);
    }
}

/// The lengths of a dynamic block with the literal 'a', the end and length
/// symbol 257 (codes '10', '11' and '0'), sent in a code length code of
/// symbols 0, 1, 2 and 18 of two bits each (codes 00, 01, 10, 11): the 258
/// literal and length code lengths, then those of `distances`, then `body`
/// and the end.
fn dynamic_block(distances: &[u32], body: impl FnOnce(&mut Writer)) -> Vec<u8> {
    literal_block(0, distances, body)
}

/// The same with `more` literal and length codes of no length after 257.
fn literal_block(more: u32, distances: &[u32], body: impl FnOnce(&mut Writer)) -> Vec<u8> {
    let mut w = Writer::default();
    // Order 16 17 18 0 8 7 9 6 10 5 11 4 12 3 13 2 14 1: 18 at 2, 0 at 3,
    // 2 at 15 and 1 at 17.
    let mut code_lengths = [0; 18];
    for at in [2, 3, 15, 17] {
        code_lengths[at] = 2;
    }
    header(
        &mut w,
        (1 + more, distances.len() as u32 - 1, 14),
        &code_lengths,
    );
    let zeros = |w: &mut Writer, n: u32| {
        w.code(3, 2).put(n - 11, 7);
    };
    let length = |w: &mut Writer, n: u32| {
        w.code(n, 2);
    };
    zeros(&mut w, 97);
    length(&mut w, 2);
    zeros(&mut w, 138);
    zeros(&mut w, 20);
    length(&mut w, 2);
    length(&mut w, 1);
    if more > 0 {
        zeros(&mut w, more);
    }
    for &d in distances {
        length(&mut w, d);
    }
    body(&mut w);
    w.code(0b11, 2);
    w.done()
}

/// A dynamic block: zlib takes a single distance code of one bit, or none,
/// and refuses a single code of two bits, which other inflaters take.
#[test]
fn takes_single_distance_codes_of_one_bit_only() {
    let copy = |w: &mut Writer| {
        w.code(0b10, 2).code(0, 1).code(0, 1);
    };
    let block = dynamic_block(&[1], copy);
    assert_eq!(
        inflate(&stream(&block, b"aaaa")).as_deref(),
        Some(&b"aaaa"[..])
    );
    let block = dynamic_block(&[1, 1], copy);
    assert_eq!(
        inflate(&stream(&block, b"aaaa")).as_deref(),
        Some(&b"aaaa"[..])
    );
    let none = dynamic_block(&[0], |w| {
        w.code(0b10, 2);
    });
    assert_eq!(inflate(&stream(&none, b"a")).as_deref(), Some(&b"a"[..]));
    let two = dynamic_block(&[2], |w| {
        w.code(0b10, 2).code(0, 1).code(0, 2);
    });
    let two = stream(&two, b"aaaa");
    assert_eq!(inflate(&two), None);
    assert_eq!(
        decompress_to_vec_zlib(&two).ok().as_deref(),
        Some(&b"aaaa"[..])
    );
    // Two codes of two bits are incomplete, three of one bit too many.
    assert_eq!(
        inflate(&stream(&dynamic_block(&[2, 2], copy), b"aaaa")),
        None
    );
    assert_eq!(
        inflate(&stream(&dynamic_block(&[1, 1, 1], copy), b"aaaa")),
        None
    );
    // A literal code of the end alone, in one bit: '1' is no code.
    let mut code_lengths = [0; 18];
    code_lengths[2] = 1;
    code_lengths[17] = 1;
    let mut w = Writer::default();
    header(&mut w, (0, 0, 14), &code_lengths);
    w.code(1, 1)
        .put(127, 7)
        .code(1, 1)
        .put(107, 7)
        .code(0, 1)
        .code(0, 1);
    let end = stream(&w.clone().code(0, 1).done(), b"");
    assert_eq!(inflate(&end), Some(vec![]));
    assert_eq!(inflate(&stream(&w.code(1, 1).done(), b"")), None);
    // No distance code: a copy fails. Codes complete at one bit and more
    // at two are too many.
    assert_eq!(inflate(&stream(&dynamic_block(&[0], copy), b"aaaa")), None);
    assert_eq!(
        inflate(&stream(&dynamic_block(&[1, 1, 2], copy), b"aaaa")),
        None
    );
}

/// At most 286 literal and length codes and 30 distance codes.
#[test]
fn takes_up_to_the_most_codes() {
    let copy = |w: &mut Writer| {
        w.code(0b10, 2).code(0, 1).code(0, 1);
    };
    let read = |block: Vec<u8>| inflate(&stream(&block, b"aaaa"));
    assert!(read(literal_block(28, &[1], copy)).is_some());
    assert!(read(literal_block(29, &[1], copy)).is_none());
    let mut distances = vec![1; 1];
    distances.resize(30, 0);
    assert!(read(literal_block(0, &distances, copy)).is_some());
    distances.push(0);
    assert!(read(literal_block(0, &distances, copy)).is_none());
}

/// A dynamic block's header and lengths are checked as zlib does.
#[test]
fn checks_dynamic_lengths() {
    let fails = |w: &mut Writer| inflate(&stream(&w.done(), b"")).is_none();
    // Too many literal or distance codes.
    let mut w = Writer::default();
    header(&mut w, (30, 0, 0), &[]);
    assert!(fails(&mut w));
    let mut w = Writer::default();
    header(&mut w, (0, 30, 0), &[]);
    assert!(fails(&mut w));
    // An incomplete code length code (16 alone, of one bit).
    let mut w = Writer::default();
    header(&mut w, (0, 0, 0), &[1, 0, 0, 0]);
    assert!(fails(&mut w));
    // 16 '0' and 17 '1': a repeat of the last length first.
    let mut w = Writer::default();
    header(&mut w, (0, 0, 0), &[1, 1, 0, 0]);
    w.code(0, 1).put(0, 2);
    assert!(fails(&mut w));
    // 0 '0' and 18 '1': runs of zeros past the end, and lengths of no end
    // of block.
    let mut w = Writer::default();
    header(&mut w, (0, 0, 0), &[0, 0, 1, 1]);
    w.code(1, 1).put(127, 7).code(1, 1).put(127, 7);
    assert!(fails(&mut w));
    let mut w = Writer::default();
    header(&mut w, (0, 0, 0), &[0, 0, 1, 1]);
    w.code(1, 1).put(127, 7).code(1, 1).put(109, 7).code(0, 1);
    assert!(fails(&mut w));
}

/// Whatever the stream, it never reads past it nor writes past the limit,
/// and what it reads, another inflater reads the same.
#[test]
fn agrees_with_another_inflater_on_any_stream() {
    let mut seed = 0x2545_f491_u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    let base = compress_to_vec_zlib(&b"movie atoms ".repeat(30), 9);
    for _ in 0..3000 {
        let mut data = base.clone();
        for _ in 0..1 + next() % 4 {
            let at = 2 + next() as usize % (data.len() - 2);
            data[at] ^= 1 << (next() % 8);
        }
        if let Ok(Some(ours)) = gzuncompress(&data, LIMIT) {
            assert_eq!(decompress_to_vec_zlib(&data).ok(), Some(ours));
        }
    }
}
