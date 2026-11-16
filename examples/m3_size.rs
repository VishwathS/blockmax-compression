//! `m3_size` (iteration M3): exact whole-grid size of the threshold hybrid (T16/24/32/48)
//! and of the same hybrid with packed sparse groups (`HybridPacked_T*`), over EVERY row
//! of a blocks grid. Every packed row is decoded back and compared with the input.
//!
//! ```text
//! m3_size --blocks ~/data/splade_128_8._blocks.bin --out ~/lsp-work/results/M3_size
//! ```
//! Output (refuses to overwrite): `<out>.md`. Streams one row at a time (RSS stays small).
//! Run it pinned and niced: `nice -n 10 taskset -c 2 target/release/examples/m3_size ...`

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use codecs::grid::Grid;
use codecs::lab::hybrid::ParkerHybridRepro;
use codecs::lab::packed_pairs::{self, HybridPacked, Mode};
use codecs::lab::{LabCodec, Parts};

const TS: [usize; 4] = [16, 24, 32, 48];

#[derive(Default, Clone, Copy)]
struct Acc {
    parts: Parts,
    sparse_groups: u64,
    pairs: u64,
    pfor_groups: u64,
    packed_groups: u64,
}

fn add(a: &mut Parts, b: Parts) {
    a.meta += b.meta;
    a.dense += b.dense;
    a.sparse += b.sparse;
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let get = |k: &str| {
        args.iter()
            .position(|a| a == k)
            .and_then(|i| args.get(i + 1))
            .map(PathBuf::from)
            .ok_or(format!("{k} is required"))
    };
    let blocks = get("--blocks")?;
    let out = get("--out")?;
    let md_path = PathBuf::from(format!("{}.md", out.display()));
    let mut md_file = std::fs::File::create_new(&md_path)
        .map_err(|e| format!("can't create {} (exists?): {e}", md_path.display()))?;
    let grid = Grid::open(&blocks).map_err(|e| e.to_string())?;
    grid.advise_sequential();
    let t0 = Instant::now();
    let mut plain = [Acc::default(); TS.len()];
    let mut packed = [Acc::default(); TS.len()];
    let mut buf = vec![0u16; grid.n_blocks()];
    for term in 0..grid.n_terms() {
        let row = grid.row(term);
        for (i, &t) in TS.iter().enumerate() {
            let c = ParkerHybridRepro::with_sparse_max(t);
            let r = c.encode(row);
            add(&mut plain[i].parts, c.parts(&r));
            for &h in r.headers() {
                if h > 8 {
                    plain[i].sparse_groups += 1;
                    plain[i].pairs += u64::from(h - 8);
                }
            }
            let p = HybridPacked { sparse_max: t };
            let r = p.encode(row);
            add(&mut packed[i].parts, p.parts(&r));
            for (g, &h) in r.headers().iter().enumerate() {
                if h > packed_pairs::PACKED_BASE {
                    packed[i].packed_groups += 1;
                }
                if h > 8 {
                    packed[i].sparse_groups += 1;
                    packed[i].pairs += u64::from(if h > packed_pairs::PACKED_BASE {
                        h - packed_pairs::PACKED_BASE
                    } else {
                        h - 8
                    });
                    let mut vals = [0u16; 256];
                    for (j, v) in row[g * 256..].iter().take(256).enumerate() {
                        vals[j] = u16::from(*v);
                    }
                    if h > packed_pairs::PACKED_BASE && packed_pairs::plan(&vals).1 == Mode::Pfor {
                        packed[i].pfor_groups += 1;
                    }
                }
            }
            p.decode_all(&r, &mut buf);
            if !buf.iter().zip(row).all(|(&a, &b)| a == u16::from(b)) {
                return Err(format!("round trip failed: term {term}, T {t}"));
            }
        }
        grid.release_row(term);
        if term % 2000 == 0 {
            eprintln!(
                "m3_size: term {term} of {} ({:.0} s)",
                grid.n_terms(),
                t0.elapsed().as_secs_f64()
            );
        }
    }
    let gb = |b: usize| b as f64 / 1e9;
    let mut md = String::new();
    writeln!(
        md,
        "# M3 exact size: threshold hybrid vs packed sparse groups (every row)\n"
    )
    .unwrap();
    writeln!(
        md,
        "Grid `{}`: {} terms × {} blocks. Every packed row was decoded and compared with the input: all equal. {:.0} s.\n",
        blocks.display(),
        grid.n_terms(),
        grid.n_blocks(),
        t0.elapsed().as_secs_f64()
    )
    .unwrap();
    writeln!(md, "| T | codec | total GB | meta GB | dense GB | sparse GB | sparse groups | pairs | bits/pair (sparse) | packed groups | of which pfor |").unwrap();
    writeln!(
        md,
        "|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|"
    )
    .unwrap();
    for (i, &t) in TS.iter().enumerate() {
        for (name, a) in [
            ("ParkerHybridRepro_T", plain[i]),
            ("HybridPacked_T", packed[i]),
        ] {
            writeln!(
                md,
                "| {t} | {name}{t} | {:.4} | {:.4} | {:.4} | {:.4} | {} | {} | {:.2} | {} | {} |",
                gb(a.parts.total()),
                gb(a.parts.meta),
                gb(a.parts.dense),
                gb(a.parts.sparse),
                a.sparse_groups,
                a.pairs,
                8.0 * a.parts.sparse as f64 / a.pairs.max(1) as f64,
                a.packed_groups,
                a.pfor_groups
            )
            .unwrap();
        }
        writeln!(
            md,
            "| {t} | **saving** | **{:.4}** | | | | | | | | |",
            gb(plain[i].parts.total()) - gb(packed[i].parts.total())
        )
        .unwrap();
    }
    md_file
        .write_all(md.as_bytes())
        .map_err(|e| e.to_string())?;
    print!("{md}");
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("m3_size: {e}");
            ExitCode::FAILURE
        }
    }
}
