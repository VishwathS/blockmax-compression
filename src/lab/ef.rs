//! `EliasFanoPosVal`: the positions of a row's nonzero values as one Elias-Fano
//! sequence (crate `sucds` 0.11.0, MIT OR Apache-2.0, `mii_sequences::EliasFano` with
//! its rank index), plus the nonzero values as plain bytes, in position order.
//!
//! This is the "position + value" layout (estimate (ii) in the stats mode) with random
//! access: window `w` covers positions `16w .. 16w + 16`; `rank` gives the index of the
//! first nonzero at or after each end, and the nonzeros in between are read with the
//! sequence's iterator. Stored bytes = sucds' serialized size of the sequence (its
//! select/rank helper structures included) + one byte per nonzero.
//! We did not write the Elias-Fano code; only this adapter.

use sucds::Serializable;
use sucds::mii_sequences::{EliasFano, EliasFanoBuilder};

use crate::lab::{LabCodec, Parts, WINDOW};

#[derive(Clone, Copy, Debug, Default)]
pub struct EliasFanoPosVal;

pub struct EfRow {
    n: usize,
    /// `None` for a row without any nonzero (sucds can't build an empty sequence).
    positions: Option<EliasFano>,
    values: Vec<u8>,
}

impl LabCodec for EliasFanoPosVal {
    type Row = EfRow;

    fn name(&self) -> String {
        "EliasFanoPosVal".into()
    }

    fn encode(&self, values: &[u8]) -> EfRow {
        let nz: Vec<(usize, u8)> = values
            .iter()
            .enumerate()
            .filter(|&(_, &v)| v != 0)
            .map(|(i, &v)| (i, v))
            .collect();
        let positions = if nz.is_empty() {
            None
        } else {
            let mut b = EliasFanoBuilder::new(values.len() as u64, nz.len())
                .expect("EliasFanoBuilder::new");
            b.extend(nz.iter().map(|&(i, _)| i as u64))
                .expect("positions are increasing and < n");
            Some(b.build().enable_rank())
        };
        EfRow {
            n: values.len(),
            positions,
            values: nz.into_iter().map(|(_, v)| v).collect(),
        }
    }

    fn len(&self, row: &EfRow) -> usize {
        row.n
    }

    fn parts(&self, row: &EfRow) -> Parts {
        Parts {
            meta: 0,
            dense: 0,
            sparse: row.positions.as_ref().map_or(0, |ef| ef.size_in_bytes()) + row.values.len(),
        }
    }

    #[inline]
    fn decode_window(&self, row: &EfRow, window: usize, out: &mut [u16; WINDOW]) {
        out.fill(0);
        let Some(ef) = &row.positions else {
            return;
        };
        let start = window * WINDOW;
        let end = (start + WINDOW).min(row.n);
        // rank(x) = number of stored positions < x (x <= universe = n).
        let lo = ef.rank(start as u64).expect("start <= n");
        let hi = ef.rank(end as u64).expect("end <= n");
        for (k, p) in (lo..hi).zip(ef.iter(lo)) {
            out[p as usize - start] = u16::from(row.values[k]);
        }
    }

    fn decode_all(&self, row: &EfRow, out: &mut [u16]) {
        assert_eq!(out.len(), row.n);
        out.fill(0);
        if let Some(ef) = &row.positions {
            for (p, &v) in ef.iter(0).zip(&row.values) {
                out[p as usize] = u16::from(v);
            }
        }
    }
}
