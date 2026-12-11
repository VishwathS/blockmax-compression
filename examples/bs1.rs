//! Offline block-size-one measurements. The largest working set is one CIFF term.
use codecs::SimdBp256;
use codecs::lab::{LabCodec, pef::PartitionedEf};
use codecs::simdbp::Kernel;
use std::error::Error;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

#[path = "bs1/sparse_directory.rs"]
mod sparse_directory;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Posting = (u32, u8);
const SB: [usize; 3] = [32, 64, 128];
const GROUP: usize = 256;
const THRESHOLDS: [usize; 2] = [32, 56];
const DISK_FLOOR: u64 = 30_000_000_000;

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn varint(input: &mut impl Read) -> io::Result<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let mut byte = [0];
        input.read_exact(&mut byte)?;
        if shift == 63 && byte[0] > 1 {
            return Err(invalid("protobuf varint overflow"));
        }
        value |= u64::from(byte[0] & 127) << shift;
        if byte[0] < 128 {
            return Ok(value);
        }
    }
    Err(invalid("unterminated protobuf varint"))
}

fn take<'a>(input: &mut &'a [u8], length: usize) -> io::Result<&'a [u8]> {
    let (value, rest) = input
        .split_at_checked(length)
        .ok_or_else(|| invalid("truncated protobuf field"))?;
    *input = rest;
    Ok(value)
}

fn message<'a>(input: &mut impl Read, buffer: &'a mut Vec<u8>, max: usize) -> io::Result<&'a [u8]> {
    let length = usize::try_from(varint(input)?).map_err(|_| invalid("message length overflow"))?;
    if length > max {
        return Err(invalid("CIFF message exceeds the expected size limit"));
    }
    buffer.resize(length, 0);
    input.read_exact(buffer)?;
    Ok(buffer)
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
            let length =
                usize::try_from(varint(input)?).map_err(|_| invalid("field length overflow"))?;
            Field::Bytes(take(input, length)?)
        }
        5 => {
            take(input, 4)?;
            Field::Other
        }
        _ => return Err(invalid("unsupported protobuf wire type")),
    };
    Ok((tag >> 3, value))
}

fn header(mut bytes: &[u8]) -> io::Result<(usize, usize, u64)> {
    let (mut version, mut terms, mut docs, mut occurrences) = (0, 0, 0, 0);
    while !bytes.is_empty() {
        if let (number, Field::Int(value)) = field(&mut bytes)? {
            match number {
                1 => version = value,
                2 => terms = value,
                3 => docs = value,
                6 => occurrences = value,
                _ => {}
            }
        }
    }
    if version != 1 || terms == 0 || docs == 0 || docs > u64::from(u32::MAX) {
        return Err(invalid("expected a nonempty CIFF v1 header"));
    }
    Ok((terms as usize, docs as usize, occurrences))
}

fn term(mut bytes: &[u8], docs: usize) -> Result<(&str, usize, Vec<Posting>)> {
    let (mut name, mut df, mut doc, mut previous) = ("", 0, 0u32, None);
    let mut nonzero = Vec::new();
    let mut count = 0;
    while !bytes.is_empty() {
        match field(&mut bytes)? {
            (1, Field::Bytes(text)) => name = std::str::from_utf8(text)?,
            (2, Field::Int(length)) => {
                df = usize::try_from(length)?;
                if df > docs {
                    return Err(invalid("term frequency exceeds document count").into());
                }
                nonzero.reserve(df.saturating_sub(nonzero.len()));
            }
            (4, Field::Bytes(mut posting)) => {
                let (mut delta, mut value) = (0, 0);
                while !posting.is_empty() {
                    match field(&mut posting)? {
                        (1, Field::Int(n)) => delta = u32::try_from(n)?,
                        (2, Field::Int(n)) => value = u8::try_from(n)?,
                        _ => {}
                    }
                }
                doc = doc
                    .checked_add(delta)
                    .ok_or_else(|| invalid("document ID overflow"))?;
                if doc as usize >= docs || previous.is_some_and(|p| p >= doc) {
                    return Err(invalid("non-increasing or out-of-range document ID").into());
                }
                previous = Some(doc);
                count += 1;
                if value != 0 {
                    nonzero.push((doc, value));
                }
            }
            _ => {}
        }
    }
    if name.is_empty() || count != df {
        return Err(invalid("term name missing or df does not match the posting count").into());
    }
    Ok((name, count, nonzero))
}

fn encoded_pef(n: usize, postings: &[Posting], verify: bool) -> usize {
    if !verify {
        let pos: Vec<_> = postings.iter().map(|p| p.0).collect();
        return PartitionedEf::position_bytes(&pos) + postings.len();
    }
    let (pos, vals): (Vec<_>, Vec<_>) = postings.iter().copied().unzip();
    let expected = PartitionedEf::position_bytes(&pos) + postings.len();
    let row = PartitionedEf::encode_postings(n, &pos, vals);
    let mut actual = Vec::with_capacity(postings.len());
    PartitionedEf::visit_postings(&row, |p, v| actual.push((p, v)));
    assert_eq!(actual, postings, "PEF round trip");
    assert_eq!(
        expected,
        PartitionedEf.parts(&row).total(),
        "PEF byte count"
    );
    expected
}

#[derive(Clone, Copy)]
struct Sizes {
    raw: usize,
    simd: usize,
    hybrid: [usize; 2],
    pairs: usize,
    pef: usize,
    split: usize,
}

impl Sizes {
    fn measure(n: usize, postings: &[Posting], verify: bool) -> Self {
        let groups = n.div_ceil(GROUP);
        // hp-lab fdir: eight u16 header words, 50 words per 32 groups,
        // and 16 zero words at the tail. Empty groups still have directory entries.
        let directory = 48 + 100 * groups.div_ceil(32);
        let mut simd = SimdBp256::headers_len(n);
        let mut hybrid = [directory; 2];
        for group in postings.chunk_by(|a, b| a.0 / 256 == b.0 / 256) {
            let width = width(group.iter().map(|p| p.1).max().unwrap());
            let dense = SimdBp256::group_data_bytes(width);
            simd += dense;
            let use_pairs = THRESHOLDS.map(|t| group.len() <= t && 2 * group.len() < dense);
            for (bytes, sparse) in hybrid.iter_mut().zip(use_pairs) {
                *bytes += if sparse { 2 * group.len() } else { dense };
            }
            if verify {
                verify_group(group, width, use_pairs);
            }
        }
        if verify {
            let packed: Vec<_> = postings
                .iter()
                .flat_map(|&(p, v)| p.to_le_bytes().into_iter().chain([v]))
                .collect();
            assert!(packed.chunks_exact(5).zip(postings).all(|(p, &item)| {
                (u32::from_le_bytes(p[..4].try_into().unwrap()), p[4]) == item
            }));
        }
        let pef = encoded_pef(n, postings, verify);
        let mut split = 0;
        let mut rebuilt = verify.then(|| vec![0; postings.len()]);
        for shift in [0, 4] {
            let part: Vec<_> = postings
                .iter()
                .filter_map(|&(pos, v)| {
                    let nibble = (v >> shift) & 15;
                    (nibble != 0).then_some((pos, nibble))
                })
                .collect();
            split += encoded_pef(n, &part, verify) - part.len() + part.len().div_ceil(2);
            if let Some(rebuilt) = &mut rebuilt {
                let values = pack(part.iter().map(|&(_, v)| v), 4);
                assert_eq!(values.len(), part.len().div_ceil(2));
                let mut source = postings.iter().enumerate().peekable();
                for (i, &(pos, _)) in part.iter().enumerate() {
                    while source.peek().unwrap().1.0 != pos {
                        source.next();
                    }
                    let (rank, _) = source.next().unwrap();
                    rebuilt[rank] |= unpack(&values, 4, i) << shift;
                }
            }
        }
        if let Some(rebuilt) = rebuilt {
            assert!(
                rebuilt.into_iter().eq(postings.iter().map(|p| p.1)),
                "split nibble round trip"
            );
        }
        Self {
            raw: n,
            simd,
            hybrid,
            pairs: 5 * postings.len(),
            pef,
            split,
        }
    }

    fn record(self, out: &mut impl Write, id: usize, level: usize) -> io::Result<()> {
        writeln!(
            out,
            "size\t{id}\t{level}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            self.raw, self.simd, self.hybrid[0], self.hybrid[1], self.pairs, self.pef, self.split
        )
    }
}

fn width(value: u8) -> usize {
    8 - value.leading_zeros() as usize
}

fn verify_group(group: &[Posting], width: usize, use_pairs: [bool; 2]) {
    let mut input = [0u16; GROUP];
    for &(pos, value) in group {
        input[pos as usize % GROUP] = u16::from(value);
    }
    let words = &mut [0u16; 128][..16 * width];
    let kernel = Kernel::best(16);
    kernel.pack(16, width, &input, words);
    let mut decoded = [0; GROUP];
    kernel.unpack(16, width, words, &mut decoded);
    assert_eq!(decoded, input, "SIMDBP / hybrid dense group round trip");
    if use_pairs.into_iter().any(|sparse| sparse) {
        let words: Vec<_> = group
            .iter()
            .map(|&(p, v)| (p as u16 & 255) | (u16::from(v) << 8))
            .collect();
        decoded.fill(0);
        for word in words {
            decoded[usize::from(word & 255)] = word >> 8;
        }
        assert_eq!(decoded, input, "hybrid sparse group round trip");
    }
}

/// Values use the low bits first. Width zero needs no payload.
fn pack(values: impl Iterator<Item = u8>, width: usize) -> Vec<u8> {
    let mut output = Vec::new();
    let mut pending = 0u16;
    let mut bits = 0;
    for value in values {
        debug_assert!((value as usize) < (1 << width));
        pending |= u16::from(value) << bits;
        bits += width;
        if bits >= 8 {
            output.push(pending as u8);
            pending >>= 8;
            bits -= 8;
        }
    }
    if bits != 0 {
        output.push(pending as u8);
    }
    output
}

fn unpack(bytes: &[u8], width: usize, rank: usize) -> u8 {
    if width == 0 {
        return 0;
    }
    let bit = rank * width;
    let pair = u16::from_le_bytes([bytes[bit / 8], bytes.get(bit / 8 + 1).copied().unwrap_or(0)]);
    ((pair >> (bit % 8)) & ((1 << width) - 1)) as u8
}

struct Stats {
    occupancy: [u64; 129],
    ratio_bins: [u64; 11],
    ratio_sum: f64,
}

impl Default for Stats {
    fn default() -> Self {
        Self {
            occupancy: [0; 129],
            ratio_bins: [0; 11],
            ratio_sum: 0.0,
        }
    }
}

fn superblocks(
    postings: &[Posting],
    size: usize,
    docs: usize,
    pos_bytes: usize,
    stats: &mut Stats,
    verify: bool,
    out: &mut impl Write,
    id: usize,
) -> io::Result<()> {
    let mut maxima = Vec::new();
    let mut residual = pos_bytes;
    let mut zero_residuals = 0;
    let mut corrections = 0;
    let mut parents = verify.then(Vec::new);
    for group in postings.chunk_by(|a, b| a.0 as usize / size == b.0 as usize / size) {
        let sb = group[0].0 as usize / size;
        let maximum = group.iter().map(|p| p.1).max().unwrap();
        maxima.push((sb as u32, maximum));
        let slots = (docs - sb * size).min(size);
        let sum: usize = group.iter().map(|p| usize::from(p.1)).sum();
        let denominator = slots * usize::from(maximum);
        stats.occupancy[group.len()] += 1;
        stats.ratio_bins[10 * sum / denominator] += 1;
        stats.ratio_sum += sum as f64 / denominator as f64;

        let delta_width = width(maximum - group.iter().map(|p| p.1).min().unwrap());
        residual += 1 + (group.len() * delta_width).div_ceil(8);
        zero_residuals += group.iter().filter(|p| p.1 == maximum).count();
        let correction = |p: &Posting| (p.1 >> 4) != (maximum >> 4);
        corrections += group.iter().filter(|p| correction(p)).count();
        if verify {
            let deltas = pack(group.iter().map(|p| maximum - p.1), delta_width);
            assert_eq!(deltas.len(), (group.len() * delta_width).div_ceil(8));
            parents
                .as_mut()
                .unwrap()
                .extend(std::iter::repeat_n(maximum >> 4, group.len()));
            for (rank, &(_, value)) in group.iter().enumerate() {
                assert_eq!(maximum - unpack(&deltas, delta_width, rank), value);
            }
        }
    }
    let slots = docs.div_ceil(size);
    let sizes = Sizes::measure(slots, &maxima, verify);
    sizes.record(out, id, size)?;
    let high_list: Vec<_> = maxima
        .iter()
        .filter_map(|&(p, v)| (v >= 16).then_some((p, v >> 4)))
        .collect();
    let high_bytes =
        encoded_pef(slots, &high_list, verify) - high_list.len() + high_list.len().div_ceil(2);
    let split_block = pos_bytes
        + postings.len().div_ceil(2)
        + postings.len().div_ceil(8)
        + corrections.div_ceil(2);
    if let Some(parents) = parents {
        let differs = |(p, high): (&Posting, &u8)| p.1 >> 4 != *high;
        let low = pack(postings.iter().map(|p| p.1 & 15), 4);
        let mask = pack(
            postings
                .iter()
                .zip(&parents)
                .map(|pair| u8::from(differs(pair))),
            1,
        );
        let exceptions = pack(
            postings
                .iter()
                .zip(&parents)
                .filter(|&pair| differs(pair))
                .map(|(p, _)| p.1 >> 4),
            4,
        );
        assert_eq!(
            pos_bytes + low.len() + mask.len() + exceptions.len(),
            split_block
        );
        let mut exception = 0;
        for (rank, (&parent, &(_, value))) in parents.iter().zip(postings).enumerate() {
            let mut high = parent;
            if unpack(&mask, 1, rank) != 0 {
                high = unpack(&exceptions, 4, exception);
                exception += 1;
            }
            assert_eq!((high << 4) | unpack(&low, 4, rank), value);
        }
        assert_eq!(exception, corrections);
    }
    writeln!(
        out,
        "variant\t{id}\t{size}\t{}\t{}\t{pos_bytes}\t{residual}\t{}\t{zero_residuals}\t{split_block}\t{high_bytes}\t{corrections}",
        maxima.len(),
        slots,
        sizes.pef
    )
}

fn free_bytes(destination: &Path) -> Result<u64> {
    let output = Command::new("df")
        .env("LC_ALL", "C")
        .args(["-B1", "--output=avail", "--"])
        .arg(destination)
        .output()?;
    if !output.status.success() {
        return Err(invalid("cannot check output filesystem free space").into());
    }
    Ok(std::str::from_utf8(&output.stdout)?
        .split_whitespace()
        .last()
        .ok_or_else(|| invalid("empty df output"))?
        .parse()?)
}

fn check_space(destination: &Path, out: &mut impl Write) -> Result<()> {
    out.flush()?;
    if free_bytes(destination)? < DISK_FLOOR {
        return Err(invalid("BS1 stopped: below 30 GB free").into());
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (directory_study, paths) = match args.as_slice() {
        [flag, rest @ ..] if flag == "--sparse-directory" => (true, rest),
        paths => (false, paths),
    };
    let [ciff, output] = paths else {
        return Err(invalid(
            "usage: bs1 [--sparse-directory] INPUT.ciff OUTPUT.tsv (output must not already exist)",
        )
        .into());
    };
    let path = PathBuf::from(output);
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if free_bytes(parent)? < DISK_FLOOR {
        return Err(invalid("BS1 requires at least 30 GB free before starting").into());
    }
    let mut input = BufReader::with_capacity(1024 * 1024, File::open(ciff)?);
    let mut out = BufWriter::new(File::create_new(&path)?);
    let mut buffer = Vec::new();
    let (terms, docs, header_occurrences) = header(message(&mut input, &mut buffer, 1024 * 1024)?)?;
    writeln!(
        out,
        "# terms\t{terms}\tdocs\t{docs}\theader_occurrences\t{header_occurrences}"
    )?;
    if directory_study {
        writeln!(
            out,
            "# term, level (0=document), groups, occupied, fdir_offsets, fdir_headers, bitmap_rank, compact_offsets, compact_headers, ef_rank, payload, tail"
        )?;
    } else {
        writeln!(out, "# term: id, CIFF df, nonzero df, name")?;
        writeln!(
            out,
            "# size: id, level (0=document), raw, SIMD256, T32+fdir, T56+fdir, pairs, PEF, independent split"
        )?;
        writeln!(
            out,
            "# variant: id, sb_size, occupied, slots, positions, residual_block, residual_super, zero_residuals, high_super_variant_block, high_super_variant_super, high_exceptions"
        )?;
    }
    let mut stats: [Stats; 3] = std::array::from_fn(|_| Stats::default());
    let mut hist = [0u64; 256];
    let (mut verified, mut total) = (0, 0u64);
    let mut checked = Instant::now();
    let limit = docs
        .checked_mul(32)
        .ok_or_else(|| invalid("term length limit overflow"))?;
    for id in 0..terms {
        if checked.elapsed() >= Duration::from_secs(5) {
            check_space(parent, &mut out)?;
            checked = Instant::now();
        }
        let (name, df, postings) = term(message(&mut input, &mut buffer, limit)?, docs)?;
        let verify = id < 8 || id % 521 == 0 || id + 1 == terms;
        verified += usize::from(verify);
        total += df as u64;
        if directory_study {
            sparse_directory::record(&mut out, id, 0, docs, &postings, verify)?;
            for size in SB {
                let maxima: Vec<_> = postings
                    .chunk_by(|a, b| a.0 as usize / size == b.0 as usize / size)
                    .map(|group| {
                        (
                            group[0].0 / size as u32,
                            group.iter().map(|p| p.1).max().unwrap(),
                        )
                    })
                    .collect();
                sparse_directory::record(&mut out, id, size, docs.div_ceil(size), &maxima, verify)?;
            }
        } else {
            hist[0] += (df - postings.len()) as u64;
            for &(_, value) in &postings {
                hist[usize::from(value)] += 1;
            }
            writeln!(out, "term\t{id}\t{df}\t{}\t{name:?}", postings.len())?;
            let sizes = Sizes::measure(docs, &postings, verify);
            sizes.record(&mut out, id, 0)?;
            for (size, stats) in SB.into_iter().zip(&mut stats) {
                superblocks(
                    &postings,
                    size,
                    docs,
                    sizes.pef - postings.len(),
                    stats,
                    verify,
                    &mut out,
                    id,
                )?;
            }
        }
        if id % 1024 == 0 {
            eprintln!("BS1 processed {}/{} terms", id + 1, terms);
        }
    }
    check_space(parent, &mut out)?;
    if !directory_study {
        for (value, count) in hist.into_iter().enumerate() {
            writeln!(out, "value\t{value}\t{count}")?;
        }
        for (size, stats) in SB.into_iter().zip(stats) {
            let occupied = stats.occupancy.iter().sum::<u64>();
            let empty = (terms * docs.div_ceil(size)) as u64 - occupied;
            writeln!(out, "occupancy\t{size}\t0\t{empty}")?;
            for (count, frequency) in stats.occupancy.into_iter().enumerate().skip(1).take(size) {
                writeln!(out, "occupancy\t{size}\t{count}\t{frequency}")?;
            }
            for (bin, count) in stats.ratio_bins.into_iter().enumerate() {
                writeln!(out, "ratio_bin\t{size}\t{bin}\t{count}")?;
            }
            writeln!(
                out,
                "ratio_mean_occupied\t{size}\t{}",
                stats.ratio_sum / occupied.max(1) as f64
            )?;
        }
    }
    writeln!(out, "complete\t{total}\t{verified}")?;
    out.flush()?;
    eprintln!("BS1 complete: {total} postings, {verified} terms round-tripped");
    Ok(())
}
