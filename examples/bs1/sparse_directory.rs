//! Compact T56 directories measured with the same 256-value payloads as fdir.
use super::{GROUP, Kernel, Posting, SimdBp256, THRESHOLDS, width};
use std::io::{self, Write};
use sucds::Serializable;
use sucds::mii_sequences::{EliasFano, EliasFanoBuilder};

const CHUNK: usize = 32;
const RANK_WORDS: usize = 8;
const ROW_HEADER: usize = 16;
const TAIL: usize = 32;

struct Bitmap {
    words: Vec<u64>,
    rank: Vec<u32>,
}

impl Bitmap {
    fn new(groups: usize, keys: &[usize]) -> Self {
        if keys.is_empty() {
            return Self {
                words: Vec::new(),
                rank: Vec::new(),
            };
        }
        let mut words = vec![0; groups.div_ceil(64)];
        for &g in keys {
            words[g / 64] |= 1u64 << (g % 64);
        }
        let mut prefix = 0;
        let rank = words
            .chunks(RANK_WORDS)
            .map(|chunk| {
                let start = prefix;
                prefix += chunk.iter().map(|word| word.count_ones()).sum::<u32>();
                start
            })
            .collect();
        Self { words, rank }
    }

    fn lookup(&self, g: usize) -> Option<usize> {
        let word = *self.words.get(g / 64)?;
        let mask = 1u64 << (g % 64);
        if word & mask == 0 {
            return None;
        }
        let chunk = g / 64 / RANK_WORDS;
        let before: u32 = self.words[chunk * RANK_WORDS..g / 64]
            .iter()
            .map(|word| word.count_ones())
            .sum();
        Some((self.rank[chunk] + before + (word & (mask - 1)).count_ones()) as usize)
    }

    fn bytes(&self) -> usize {
        8 * self.words.len() + 4 * self.rank.len()
    }
}

fn elias_fano(groups: usize, keys: &[usize]) -> Option<EliasFano> {
    if keys.is_empty() {
        return None;
    }
    let mut builder = EliasFanoBuilder::new(groups as u64, keys.len()).unwrap();
    builder.extend(keys.iter().map(|&g| g as u64)).unwrap();
    Some(builder.build().enable_rank())
}

fn ef_lookup(ef: &EliasFano, g: usize) -> Option<usize> {
    let rank = ef.rank(g as u64).unwrap();
    (rank != ef.rank(g as u64 + 1).unwrap()).then_some(rank)
}

#[derive(Default)]
struct CompactPayload {
    // Each chunk of up to 32 occupied groups shares an absolute word offset.
    bases: Vec<u32>,
    offsets: Vec<u16>,
    kinds: Vec<u8>,
    data: Vec<u16>,
}

impl CompactPayload {
    fn append(&mut self, group: &[Posting], kind: u8) {
        if self.kinds.len().is_multiple_of(CHUNK) {
            self.bases.push(u32::try_from(self.data.len()).unwrap());
        }
        self.offsets
            .push(u16::try_from(self.data.len() - *self.bases.last().unwrap() as usize).unwrap());
        self.kinds.push(kind);
        if kind > 8 {
            self.data.extend(
                group
                    .iter()
                    .map(|&(p, v)| (p as u16 & 255) | (u16::from(v) << 8)),
            );
        } else {
            let mut values = [0; GROUP];
            for &(p, v) in group {
                values[p as usize % GROUP] = u16::from(v);
            }
            let start = self.data.len();
            self.data.resize(start + usize::from(kind) * 16, 0);
            Kernel::best(16).pack(16, kind as usize, &values, &mut self.data[start..]);
        }
    }

    fn decode(&self, rank: Option<usize>) -> [u16; GROUP] {
        let mut values = [0; GROUP];
        if let Some(rank) = rank {
            let start = self.bases[rank / CHUNK] as usize + usize::from(self.offsets[rank]);
            let kind = usize::from(self.kinds[rank]);
            if kind > 8 {
                for &word in &self.data[start..start + kind - 8] {
                    values[usize::from(word & 255)] = word >> 8;
                }
            } else {
                Kernel::best(16).unpack(
                    16,
                    kind,
                    &self.data[start..start + kind * 16],
                    &mut values,
                );
            }
        }
        values
    }
}

pub(super) fn record(
    out: &mut impl Write,
    term: usize,
    level: usize,
    len: usize,
    postings: &[Posting],
    verify: bool,
) -> io::Result<()> {
    let groups = len.div_ceil(GROUP);
    let mut keys = Vec::new();
    let mut bytes = 0;
    let mut sample = verify.then(CompactPayload::default);
    for group in postings.chunk_by(|a, b| a.0 as usize / GROUP == b.0 as usize / GROUP) {
        keys.push(group[0].0 as usize / GROUP);
        let bits = width(group.iter().map(|p| p.1).max().unwrap());
        let dense_bytes = SimdBp256::group_data_bytes(bits);
        let sparse = group.len() <= THRESHOLDS[1] && 2 * group.len() < dense_bytes;
        let (size, kind) = if sparse {
            (2 * group.len(), 8 + group.len())
        } else {
            (dense_bytes, bits)
        };
        bytes += size;
        if let Some(sample) = &mut sample {
            sample.append(group, kind as u8);
        }
    }

    let occupied = keys.len();
    let offsets = 4 * occupied.div_ceil(CHUNK) + 2 * occupied;
    let bitmap = Bitmap::new(groups, &keys);
    let ef = elias_fano(groups, &keys);
    let ef_bytes = ef.as_ref().map_or(0, Serializable::size_in_bytes);
    if let Some(sample) = sample {
        assert_eq!(2 * sample.data.len(), bytes);
        assert_eq!(4 * sample.bases.len() + 2 * sample.offsets.len(), offsets);
        assert_eq!(sample.kinds.len(), occupied);
        let ef = ef.map(|ef| {
            let mut serialized = Vec::new();
            ef.serialize_into(&mut serialized).unwrap();
            assert_eq!(serialized.len(), ef_bytes);
            EliasFano::deserialize_from(serialized.as_slice()).unwrap()
        });
        let mut postings = postings.iter().peekable();
        for g in 0..groups {
            let mut expected = [0; GROUP];
            while postings.peek().is_some_and(|p| p.0 as usize / GROUP == g) {
                let &(p, v) = postings.next().unwrap();
                expected[p as usize % GROUP] = u16::from(v);
            }
            let bitmap_rank = bitmap.lookup(g);
            let ef_rank = ef.as_ref().and_then(|ef| ef_lookup(ef, g));
            assert_eq!(bitmap_rank, ef_rank);
            assert_eq!(sample.decode(bitmap_rank), expected, "bitmap group {g}");
            assert_eq!(sample.decode(ef_rank), expected, "EF group {g}");
        }
        assert!(postings.next().is_none());
    }

    let chunks = groups.div_ceil(CHUNK);
    let baseline_directory = 68 * chunks;
    let baseline_headers = ROW_HEADER + 32 * chunks;
    let headers = ROW_HEADER + occupied;
    writeln!(
        out,
        "{term}\t{level}\t{groups}\t{occupied}\t{baseline_directory}\t{baseline_headers}\t{}\t{}\t{headers}\t{}\t{bytes}\t{TAIL}",
        bitmap.bytes(),
        offsets,
        ef_bytes
    )
}
