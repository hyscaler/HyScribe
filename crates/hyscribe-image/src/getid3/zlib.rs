// SPDX-License-Identifier: AGPL-3.0-or-later

//! PHP's `gzuncompress()`: a zlib stream (RFC 1950) of deflate blocks
//! (RFC 1951) as zlib's `inflate()` takes it, for the compressed movie
//! atom. zlib is stricter than the inflaters at hand about degenerate
//! Huffman codes, so the stream is read here by its rules: a code may be
//! incomplete only where it is a single code of one bit, a header must
//! check, the Adler-32 sum must match. PHP passes the string's closing
//! zero byte as input too, and ignores what follows the stream. The
//! output is bounded by the caller; past it the stream is left.

use crate::meta::Unported;

/// The longest code, in bits.
const BITS: usize = 15;

/// The base length and extra bits of each length symbol from 257.
const LENGTHS: [(u16, u32); 29] = [
    (3, 0),
    (4, 0),
    (5, 0),
    (6, 0),
    (7, 0),
    (8, 0),
    (9, 0),
    (10, 0),
    (11, 1),
    (13, 1),
    (15, 1),
    (17, 1),
    (19, 2),
    (23, 2),
    (27, 2),
    (31, 2),
    (35, 3),
    (43, 3),
    (51, 3),
    (59, 3),
    (67, 4),
    (83, 4),
    (99, 4),
    (115, 4),
    (131, 5),
    (163, 5),
    (195, 5),
    (227, 5),
    (258, 0),
];

/// The base distance and extra bits of each distance symbol.
const DISTANCES: [(u16, u32); 30] = [
    (1, 0),
    (2, 0),
    (3, 0),
    (4, 0),
    (5, 1),
    (7, 1),
    (9, 2),
    (13, 2),
    (17, 3),
    (25, 3),
    (33, 4),
    (49, 4),
    (65, 5),
    (97, 5),
    (129, 6),
    (193, 6),
    (257, 7),
    (385, 7),
    (513, 8),
    (769, 8),
    (1025, 9),
    (1537, 9),
    (2049, 10),
    (3073, 10),
    (4097, 11),
    (6145, 11),
    (8193, 12),
    (12289, 12),
    (16385, 13),
    (24577, 13),
];

/// The order the code length code's lengths are sent in.
const ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// The input, read a bit at a time from the low bit of each byte. Past
/// its end it reads zero bits and marks that it did, which fails the
/// stream: the readers check the mark once a symbol and at the end.
struct Input<'a> {
    data: &'a [u8],
    at: usize,
    bits: u32,
    count: u32,
    past: bool,
}

impl Input<'_> {
    /// The next byte of the input, zero past its end.
    fn next(&mut self) -> u32 {
        let byte = self.data.get(self.at).copied();
        self.past |= byte.is_none();
        self.at += 1;
        u32::from(byte.unwrap_or_default())
    }

    /// The next `need` bits, at most 16.
    fn bits(&mut self, need: u32) -> u32 {
        let mut value = self.bits;
        while self.count < need {
            value += self.next() << self.count;
            self.count += 8;
        }
        self.bits = value >> need;
        self.count -= need;
        value & ((1 << need) - 1)
    }

    /// The next whole byte, the bits left of the current one dropped.
    fn byte(&mut self) -> u32 {
        self.bits = 0;
        self.count = 0;
        self.next()
    }
}

/// A canonical Huffman code: the number of codes of each length and the
/// symbols in code order.
struct Code {
    counts: [u16; BITS + 1],
    symbols: Vec<u16>,
}

impl Code {
    /// The code of `lengths`, and how far it is from complete: negative
    /// where it is over-subscribed, positive where it is incomplete.
    fn new(lengths: &[u8]) -> (Self, i32) {
        let counts: [u16; BITS + 1] = std::array::from_fn(|bits| {
            lengths.iter().filter(|&&l| usize::from(l) == bits).count() as u16
        });
        let mut left = 1i32;
        for &count in counts.iter().skip(1) {
            left = left * 2 - i32::from(count);
            if left < 0 {
                break;
            }
        }
        let mut symbols: Vec<u16> = (0..lengths.len() as u16).collect();
        symbols.retain(|&s| lengths.get(usize::from(s)).is_some_and(|&l| l != 0));
        symbols.sort_by_key(|&s| lengths.get(usize::from(s)).copied());
        let left = if usize::from(counts[0]) == lengths.len() {
            0
        } else {
            left
        };
        (Code { counts, symbols }, left)
    }

    /// Whether zlib takes the code of `lengths` for literals and lengths
    /// or distances: complete, or a single code of one bit.
    fn usable(lengths: &[u8]) -> Option<Self> {
        let (code, left) = Self::new(lengths);
        let single = usize::from(code.counts[1]) == code.symbols.len();
        ((left == 0 || single) && left >= 0).then_some(code)
    }

    /// The next symbol, or `None` for a code that is not one or the end.
    fn decode(&self, input: &mut Input<'_>) -> Option<u16> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for &count in self.counts.iter().skip(1) {
            code += input.bits(1) as i32;
            let count = i32::from(count);
            if code - count < first {
                return self.symbols.get((index + code - first) as usize).copied();
            }
            index += count;
            first = (first + count) * 2;
            code *= 2;
        }
        None
    }
}

/// Why a stream stops before its end.
enum Stop {
    /// zlib fails on it: PHP's `false`.
    Fails,
    /// The output would pass its limit.
    Limit,
}

use Stop::Fails;

/// The output, bounded.
struct Output {
    data: Vec<u8>,
    limit: usize,
}

impl Output {
    fn push(&mut self, byte: u8) -> Result<(), Stop> {
        if self.data.len() >= self.limit {
            return Err(Stop::Limit);
        }
        self.data.push(byte);
        Ok(())
    }
}

/// The symbols of a Huffman coded block, to its end.
fn symbols(
    input: &mut Input<'_>,
    out: &mut Output,
    lengths: &Code,
    distances: &Code,
) -> Result<(), Stop> {
    loop {
        let symbol = lengths.decode(input).ok_or(Fails)?;
        if input.past {
            return Err(Fails);
        }
        if symbol < 256 {
            out.push(symbol as u8)?;
            continue;
        }
        if symbol == 256 {
            return Ok(());
        }
        let &(base, extra) = LENGTHS.get(usize::from(symbol - 257)).ok_or(Fails)?;
        let length = usize::from(base) + input.bits(extra) as usize;
        let symbol = distances.decode(input).ok_or(Fails)?;
        // Never past the table: no distance code has more symbols.
        let (base, extra) = DISTANCES
            .get(usize::from(symbol))
            .copied()
            .unwrap_or_default();
        let distance = usize::from(base) + input.bits(extra) as usize;
        let start = out.data.len().checked_sub(distance).ok_or(Fails)?;
        for at in start..start + length {
            out.push(out.data.get(at).copied().unwrap_or_default())?;
        }
    }
}

/// A stored block: its length, the length's complement and its bytes.
fn stored(input: &mut Input<'_>, out: &mut Output) -> Result<(), Stop> {
    let length = input.byte() + input.byte() * 256;
    let complement = input.byte() + input.byte() * 256;
    if length + complement != 0xffff {
        return Err(Fails);
    }
    for _ in 0..length {
        let byte = input.byte();
        if input.past {
            return Err(Fails);
        }
        out.push(byte as u8)?;
    }
    Ok(())
}

/// A block of the fixed codes.
fn fixed(input: &mut Input<'_>, out: &mut Output) -> Result<(), Stop> {
    let lengths: [u8; 288] = std::array::from_fn(|symbol| match symbol {
        144..=255 => 9,
        256..=279 => 7,
        _ => 8,
    });
    let (lengths, _) = Code::new(&lengths);
    let (distances, _) = Code::new(&[5; 30]);
    symbols(input, out, &lengths, &distances)
}

/// A block of codes of its own, sent as lengths in a code of their own.
fn dynamic(input: &mut Input<'_>, out: &mut Output) -> Result<(), Stop> {
    let literals = input.bits(5) as usize + 257;
    let distances = input.bits(5) as usize + 1;
    let codes = input.bits(4) as usize + 4;
    if literals > 286 || distances > 30 {
        return Err(Fails);
    }
    let sent: Vec<u8> = (0..codes).map(|_| input.bits(3) as u8).collect();
    let code_lengths: [u8; 19] = std::array::from_fn(|symbol| {
        let at = ORDER.iter().position(|&s| s == symbol);
        at.and_then(|at| sent.get(at)).copied().unwrap_or_default()
    });
    let (code, left) = Code::new(&code_lengths);
    if left != 0 {
        return Err(Fails);
    }
    let mut lengths = vec![0u8; literals + distances];
    let mut at = 0;
    while at < lengths.len() {
        let (value, repeat) = match code.decode(input).ok_or(Fails)? {
            symbol @ 0..=15 => (symbol as u8, 1),
            16 => {
                let last = at.checked_sub(1).and_then(|last| lengths.get(last));
                (*last.ok_or(Fails)?, 3 + input.bits(2))
            }
            17 => (0, 3 + input.bits(3)),
            _ => (0, 11 + input.bits(7)),
        };
        let fill = lengths.get_mut(at..at + repeat as usize).ok_or(Fails)?;
        fill.fill(value);
        at += fill.len();
    }
    if lengths.get(256) == Some(&0) {
        return Err(Fails);
    }
    let (literal_lengths, distance_lengths) = lengths.split_at(literals);
    let literal_code = Code::usable(literal_lengths).ok_or(Fails)?;
    let distance_code = Code::usable(distance_lengths).ok_or(Fails)?;
    symbols(input, out, &literal_code, &distance_code)
}

/// The Adler-32 sum of `data`.
fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    b * 65536 + a
}

/// The stream of `input` read to its sum.
fn stream(input: &mut Input<'_>, out: &mut Output) -> Result<(), Stop> {
    let (method, flags) = (input.byte(), input.byte());
    let checked = (method * 256 + flags) % 31 == 0;
    if !checked || method & 0x0f != 8 || method >> 4 > 7 || flags & 0x20 != 0 {
        return Err(Fails);
    }
    loop {
        let last = input.bits(1);
        match input.bits(2) {
            0 => stored(input, out)?,
            1 => fixed(input, out)?,
            2 => dynamic(input, out)?,
            _ => return Err(Fails),
        }
        if last == 1 {
            break;
        }
    }
    let mut sum = 0u32;
    for _ in 0..4 {
        sum = sum * 256 + input.byte();
    }
    if input.past || sum != adler32(&out.data) {
        return Err(Fails);
    }
    Ok(())
}

/// `gzuncompress( $data )`: the bytes, `Ok(None)` for PHP's `false`, and
/// [`Unported`] where the output would pass `limit` bytes.
pub(super) fn gzuncompress(data: &[u8], limit: usize) -> Result<Option<Vec<u8>>, Unported> {
    let terminated = [data, &[0]].concat();
    let mut input = Input {
        data: &terminated,
        at: 0,
        bits: 0,
        count: 0,
        past: false,
    };
    let mut out = Output {
        data: Vec::new(),
        limit,
    };
    match stream(&mut input, &mut out) {
        Ok(()) => Ok(Some(out.data)),
        Err(Fails) => Ok(None),
        Err(Stop::Limit) => Err(Unported),
    }
}

#[cfg(test)]
mod tests;
