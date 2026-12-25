//! Streams a CIFF file one term at a time (as `examples/bs1_bench.rs`, which is frozen and
//! cannot be imported), and also returns the term's text, which queries need.

use std::io::{self, Read};

use crate::bs1::Posting;

fn invalid(m: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, m)
}

fn varint(input: &mut impl Read) -> io::Result<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let mut byte = [0];
        input.read_exact(&mut byte)?;
        if shift == 63 && byte[0] > 1 {
            return Err(invalid("varint overflow"));
        }
        value |= u64::from(byte[0] & 127) << shift;
        if byte[0] < 128 {
            return Ok(value);
        }
    }
    Err(invalid("unterminated varint"))
}

fn take<'a>(input: &mut &'a [u8], n: usize) -> io::Result<&'a [u8]> {
    let (value, rest) = input
        .split_at_checked(n)
        .ok_or_else(|| invalid("truncated field"))?;
    *input = rest;
    Ok(value)
}

enum Field<'a> {
    Int(u64),
    Bytes(&'a [u8]),
    Other,
}

fn field<'a>(input: &mut &'a [u8]) -> io::Result<(u64, Field<'a>)> {
    let tag = varint(input)?;
    let value = match tag & 7 {
        0 => Field::Int(varint(input)?),
        1 => {
            take(input, 8)?;
            Field::Other
        }
        2 => {
            let n = varint(input)? as usize;
            Field::Bytes(take(input, n)?)
        }
        5 => {
            take(input, 4)?;
            Field::Other
        }
        _ => return Err(invalid("unsupported wire type")),
    };
    Ok((tag >> 3, value))
}

/// Reads one length-prefixed message.
pub fn message(input: &mut impl Read, max: usize) -> io::Result<Vec<u8>> {
    let n = varint(input)? as usize;
    if n > max {
        return Err(invalid("message exceeds the size limit"));
    }
    let mut buffer = vec![0; n];
    input.read_exact(&mut buffer)?;
    Ok(buffer)
}

/// (terms, documents).
pub fn header(mut bytes: &[u8]) -> io::Result<(usize, u32)> {
    let (mut version, mut terms, mut docs) = (0, 0, 0);
    while !bytes.is_empty() {
        if let (number, Field::Int(v)) = field(&mut bytes)? {
            match number {
                1 => version = v,
                2 => terms = v,
                3 => docs = v,
                _ => {}
            }
        }
    }
    if version != 1 || terms == 0 || docs == 0 {
        return Err(invalid("expected a nonempty CIFF v1 header"));
    }
    let docs = u32::try_from(docs).map_err(|_| invalid("too many documents"))?;
    Ok((terms as usize, docs))
}

/// The text of a term message (its first field in practice, so this is cheap).
pub fn term_name(mut bytes: &[u8]) -> io::Result<&str> {
    while !bytes.is_empty() {
        if let (1, Field::Bytes(name)) = field(&mut bytes)? {
            return std::str::from_utf8(name).map_err(|_| invalid("term is not UTF-8"));
        }
    }
    Err(invalid("term without a name"))
}

/// The nonzero postings of a term message, checked.
pub fn postings(mut bytes: &[u8], docs: u32) -> io::Result<Vec<Posting>> {
    let (mut df, mut count, mut doc, mut previous) = (0, 0, 0u32, None);
    let mut out = Vec::new();
    while !bytes.is_empty() {
        match field(&mut bytes)? {
            (2, Field::Int(n)) => {
                df = n;
                out.reserve(n.min(u64::from(docs)) as usize);
            }
            (4, Field::Bytes(mut posting)) => {
                let (mut delta, mut value) = (0, 0);
                while !posting.is_empty() {
                    match field(&mut posting)? {
                        (1, Field::Int(n)) => delta = n,
                        (2, Field::Int(n)) => value = n,
                        _ => {}
                    }
                }
                let next = u64::from(doc) + delta;
                if next >= u64::from(docs) || previous.is_some_and(|p| u64::from(p) >= next) {
                    return Err(invalid("documents out of order or out of range"));
                }
                doc = next as u32;
                previous = Some(doc);
                count += 1;
                let value = u8::try_from(value).map_err(|_| invalid("impact above 255"))?;
                if value != 0 {
                    out.push((doc, value));
                }
            }
            _ => {}
        }
    }
    if count != df {
        return Err(invalid("df does not match the posting count"));
    }
    Ok(out)
}
