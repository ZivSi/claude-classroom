//! Unpacks what T3 Code sends packed (gzip, RFC 1952 and 1951). A chat is fifteen times smaller that way, which counts on a weak line.

/// None if it is damaged, or larger than `limit`.
pub fn gunzip(packed: &[u8], limit: usize) -> Option<Vec<u8>> {
    let [0x1f, 0x8b, 8, flags, _, _, _, _, _, _, rest @ ..] = packed else { return None };
    // T3 Code sends none of the parts that can stand here, such as the name of a file.
    let (0, Some((content, end))) = (*flags, rest.split_last_chunk::<8>()) else { return None };
    let size = u32::from_le_bytes([end[4], end[5], end[6], end[7]]) as usize;
    let text = inflate(&mut Bits { bytes: content, held: 0, count: 0 }, limit)?;
    (text.len() == size).then_some(text)
}

struct Bits<'a> {
    bytes: &'a [u8],
    held: u32,
    count: u32,
}

impl Bits<'_> {
    /// At most 16.
    fn take(&mut self, count: u32) -> Option<usize> {
        while self.count < count {
            let (first, rest) = self.bytes.split_first()?;
            self.held |= u32::from(*first) << self.count;
            self.count += 8;
            self.bytes = rest;
        }
        let bits = self.held & ((1 << count) - 1);
        self.held >>= count;
        self.count -= count;
        Some(bits as usize)
    }
}

/// How many codes there are of each length, and what they mean, in their order.
struct Codes {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Codes {
    fn new(lengths: &[usize]) -> Codes {
        let mut counts = [0; 16];
        let mut symbols = Vec::with_capacity(lengths.len());
        for (length, count) in counts.iter_mut().enumerate().skip(1) {
            let before = symbols.len();
            symbols.extend(lengths.iter().enumerate().filter(|(_, l)| **l == length).map(|(symbol, _)| symbol as u16));
            *count = (symbols.len() - before) as u16;
        }
        Codes { counts, symbols }
    }

    fn read(&self, bits: &mut Bits) -> Option<usize> {
        let (mut code, mut first, mut index) = (0, 0, 0);
        for count in self.counts.iter().skip(1).map(|count| i32::from(*count)) {
            code |= bits.take(1)? as i32;
            if code - count < first {
                return self.symbols.get(usize::try_from(index + code - first).ok()?).map(|s| usize::from(*s));
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }
}

/// The smallest length or distance of each symbol, and how many bits more follow.
const LENGTHS: [(usize, u32); 29] = [(3, 0), (4, 0), (5, 0), (6, 0), (7, 0), (8, 0), (9, 0), (10, 0), (11, 1), (13, 1), (15, 1), (17, 1), (19, 2),
    (23, 2), (27, 2), (31, 2), (35, 3), (43, 3), (51, 3), (59, 3), (67, 4), (83, 4), (99, 4), (115, 4), (131, 5), (163, 5), (195, 5), (227, 5),
    (258, 0)];
const DISTANCES: [(usize, u32); 30] = [(1, 0), (2, 0), (3, 0), (4, 0), (5, 1), (7, 1), (9, 2), (13, 2), (17, 3), (25, 3), (33, 4), (49, 4), (65, 5),
    (97, 5), (129, 6), (193, 6), (257, 7), (385, 7), (513, 8), (769, 8), (1025, 9), (1537, 9), (2049, 10), (3073, 10), (4097, 11), (6145, 11),
    (8193, 12), (12289, 12), (16385, 13), (24577, 13)];
/// The order in which the lengths of the codes for the lengths of the codes come.
const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

fn inflate(bits: &mut Bits, limit: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let is_last = bits.take(1)? == 1;
        let (letters, distances) = match bits.take(2)? {
            0 => {
                bits.take(bits.count % 8)?;
                let (size, inverse) = (bits.take(16)?, bits.take(16)?);
                if size != !inverse & 0xffff || out.len() + size > limit {
                    return None;
                }
                for _ in 0..size {
                    out.push(bits.take(8)? as u8);
                }
                if is_last {
                    return Some(out);
                }
                continue;
            }
            1 => {
                let lengths: Vec<usize> = (0..288).map(|n| match n { 0..=143 => 8, 144..=255 => 9, 256..=279 => 7, _ => 8 }).collect();
                (Codes::new(&lengths), Codes::new(&[5; 30]))
            }
            2 => codes(bits)?,
            _ => return None,
        };
        loop {
            let (length, more) = match letters.read(bits)? {
                letter @ 0..=255 => {
                    if out.len() >= limit {
                        return None;
                    }
                    out.push(letter as u8);
                    continue;
                }
                256 => break,
                symbol => *LENGTHS.get(symbol - 257)?,
            };
            let length = length + bits.take(more)?;
            let (distance, more) = *DISTANCES.get(distances.read(bits)?)?;
            let from = out.len().checked_sub(distance + bits.take(more)?)?;
            if out.len() + length > limit {
                return None;
            }
            // It can repeat what it is just writing.
            for at in from..from + length {
                out.push(*out.get(at)?);
            }
        }
        if is_last {
            return Some(out);
        }
    }
}

fn codes(bits: &mut Bits) -> Option<(Codes, Codes)> {
    let (letters, distances, count) = (bits.take(5)? + 257, bits.take(5)? + 1, bits.take(4)? + 4);
    let mut lengths = [0; 19];
    for place in ORDER.iter().take(count) {
        *lengths.get_mut(*place)? = bits.take(3)?;
    }
    let codes = Codes::new(&lengths);
    let mut lengths: Vec<usize> = Vec::new();
    while lengths.len() < letters + distances {
        let (length, times) = match codes.read(bits)? {
            16 => (*lengths.last()?, 3 + bits.take(2)?),
            17 => (0, 3 + bits.take(3)?),
            18 => (0, 11 + bits.take(7)?),
            length => (length, 1),
        };
        lengths.extend(std::iter::repeat_n(length, times));
    }
    if lengths.len() != letters + distances {
        return None;
    }
    let (letters, distances) = lengths.split_at(letters);
    Some((Codes::new(letters), Codes::new(distances)))
}

#[cfg(test)]
mod tests {
    use super::*;
    const STORED: &[u8] = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\x03\x01\x05\x00\xfa\xffhello\x86\xa6\x106\x05\x00\x00\x00";
    const USUAL: &[u8] = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\x03KLJD\x83:\x0a\x89y)\x0a\x87W\x02\x00g\x0b\x0b\xb1\x1a\x00\x00\x00";
    const OWN: &[u8] = include_bytes!("gunzip-test.gz");

    #[test]
    fn unpacks_what_others_have_packed() {
        // Not packed at all, with the usual codes, and with codes of its own.
        assert_eq!(Some(b"hello".to_vec()), gunzip(STORED, 100));
        assert_eq!(Some(b"ababababababababab, and \xc3\xa9".to_vec()), gunzip(USUAL, 100));
        let numbers: String = (0..900).map(|n| format!("{{\"id\":{},\"kind\":\"tool\"}},", n * n)).collect();
        assert_eq!(numbers.as_bytes(), gunzip(OWN, 1 << 20).unwrap());
        assert_eq!(None, gunzip(OWN, numbers.len() - 1), "too large");
    }

    #[test]
    fn damage_is_never_more_than_a_no() {
        for whole in [STORED, USUAL, OWN] {
            for size in 0..whole.len().min(600) {
                assert_eq!(None, gunzip(&whole[..size], 1 << 20));
            }
            for at in 0..whole.len().min(1500) {
                for change in [1, 0x80, 0xff] {
                    let mut bad = whole.to_vec();
                    bad[at] ^= change;
                    let _ = gunzip(&bad, 1 << 16);
                }
            }
        }
    }
}
