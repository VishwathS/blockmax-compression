id: 20261225-01
expected_minutes: 8
hard_limit_minutes: 24
geometry: 32/1,64/1,128/1

Format name to register: `optpfd_pfor32_sbd` (file `src/bs1/formats/optpfd_pfor32_sbd.rs`).
Benchmark: `bs1_bench --format optpfd_pfor32_sbd --sb 32,64,128`.

1. Question. How many bytes does it cost to store document positions with a simpler block codec (OptPFD) instead of
   binary interpolative coding, the smallest but slowest position coder we have? No such codec has a measured row at
   block size 1. Serves the goal: it prices a position coder that search might afford.

2. Hypothesis and mechanism. OptPFD stores the gaps between neighbouring documents. In each block of 128 postings it
   picks one bit width, packs the low bits of every gap at that width, and stores the few larger gaps separately as
   exceptions. Decoding is a plain unpack, a patch loop and a running sum, with no recursion. It should be larger than
   interpolative coding, because one width serves a whole block that mixes dense runs and jumps, while interpolative
   coding adapts at every document. This lab version also pays a 4-byte header per block (0.25 bits per posting).

3. Prediction, written before the run. Positions cost 5.04 bits per posting with interpolative coding and 6.07 with
   the lab's partitioned Elias-Fano (both estimated by subtraction). OptPFD: about 6.0 bits, range 5.6 to 6.6 (a
   judgement, not a model). One bit per posting is 187.6 MB, so the block level grows by about 180 MB (105 to 293).
   blocks= about 2,459 MB (range 2,384 to 2,572) against 2,279,086,539 for `bic_pfor32_sbd`, the same at every S.
   superblocks= exactly 442,673,956 / 335,662,805 / 247,531,755 at 32 / 64 / 128.
   Total about 2,902 / 2,795 / 2,707 MB.

4. What changes, what stays fixed. Baseline: `bic_pfor32_sbd` (20261216-05). Only the payload of each position block
   changes. Keep the u32 posting count, blocks of 128, and the two varints per block (last document as a gap from
   `lo`, payload byte length). The payload becomes `lab::optpfd::pfd_encode` of the gaps of the block's other documents:
   each document minus the previous one minus 1, the first one minus `lo`. The last document's gap is not stored again,
   as in the baseline. A block with one posting has an empty payload (length 0). Block values (`bic_pfor32_sbd::
   write_values` / `read_values`), derived superblock positions and the superblock level are unchanged; make existing
   helpers `pub(super)` where needed. `pfd_decode` may read a word past its input: decode from a zero-padded copy or
   guard it, and do not store padding. Do not change what `src/lab/optpfd.rs` writes.
   Unit tests: empty term; one posting (document 0 and the last document); 127, 128, 129 and 257 postings; a fully
   dense run; one very large gap in a dense block; random lists; blocks= identical for S = 32, 64, 128; superblocks and
   the value bytes equal `bic_pfor32_sbd`; a corrupted gap changes the decode.

5. Measurement and baseline. Exact bytes and round trip of all terms. Lead with the blocks= difference from
   `bic_pfor32_sbd`, in MB and in bits per posting (difference x 8 / 1,500,950,638): positions are the only change, so
   it is a measured difference. Then dense `simdbp`, `pef`, and the bare best `bic_pfor32_sbd_res`. No directory is
   counted.

6. Success (as a measurement): round trip on all terms, superblocks= exact, blocks= identical at every S. As a
   candidate for a searchable layout it is interesting if the extra cost is at most 190 MB (about 1 bit per posting, no
   worse than lab partitioned Elias-Fano). Above 293 MB, the "one width per 128" loss is larger than assumed. Smaller
   than the baseline would be a surprise: check for missing bytes first. Do not claim it is faster: nothing here
   measures read cost. Stop: no tuning of block size or header.

7. Run time. `bic_pfor32_sbd` took 163 s in the benchmark. The encoder tries every width for each block, so planned 8.

