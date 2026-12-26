# Draft update for Parker (Vishwath sends it himself)

Status: draft, provisional numbers.

Hi Parker,

Quick one on block size 1. I now have a benchmark that writes out the real bytes for every term and checks that
every term decodes back exactly. That way the sizes aren't just estimates anymore.

First thing I ran through it was Partitioned Elias-Fano. Each term's doc ids are split into chunks, each chunk is
Elias-Fano coded, and each value is one byte. It's a simplified version of the Ottaviano and Venturini one.
Both levels together, on BP-ordered SPLADE v3:

| superblock size | total size |
|---|---:|
| 32 docs | 3.34 GB |
| 64 docs | 3.15 GB |
| 128 docs | 3.00 GB |

The doc-level part is 2.64 GB no matter the superblock size, and about 1.5 GB of that is just the value bytes.
The superblock part is what shrinks as superblocks get bigger. These are sizes only, nothing on speed yet.

I also tried your idea of keeping the high bits at the superblock level. Each doc stores the low 4 bits of its
value, plus one flag bit that says "my high 4 bits are not the same as my superblock max's". Docs with the flag
also store their real high 4 bits. The superblock level stays the same as above (full maxes).

| superblock size | high bits at superblock | change vs Elias-Fano above |
|---|---:|---:|
| 32 docs | 3.24 GB | -105 MB (-3.2 %) |
| 64 docs | 3.11 GB | -38 MB (-1.2 %) |
| 128 docs | 3.02 GB | +18 MB (+0.6 %) |

So it's a small win at 32 and 64 and a small loss at 128. The reason is that most docs are well below their
superblock max, so the high bits differ for 61 % of docs at 32, 70 % at 64 and 77 % at 128. A value then costs
4 + 1 + 4 x 0.70 = 7.8 bits at 64 instead of 8. My earlier estimate (2.88 GB) was too low because it left out the
low bits of the superblock maxes. I still need to check whether plain bit-packing of the values (no superblock
prediction) would get the same gain.

Then I checked that. Plain bit-packing: cut each term's values into runs of 32, store each run at the width of
its largest value (same rule as SIMDBP groups, but over postings, not docs), with a 4-bit width per run. Both
levels, same Elias-Fano positions:

| superblock size | plain packing | vs Elias-Fano | vs high bits at superblock |
|---|---:|---:|---:|
| 32 docs | 3.20 GB | -140 MB (-4.2 %) | -34 MB |
| 64 docs | 3.02 GB | -132 MB (-4.2 %) | -94 MB |
| 128 docs | 2.88 GB | -127 MB (-4.2 %) | -146 MB |

So plain packing beats the superblock trick on its own everywhere. That doesn't mean the trick is useless; the two
could be combined, and I haven't tried that yet. But packing only gets values from 8 to about 7.4 bits, because one
big value in a run of 32 sets the width for all of them. Next I want to try packing with exceptions (big values
stored separately), which should do better. Sizes only again, and there's no directory to jump into the middle
of a list yet, which a real search would need.

One more easy one. At block size 1 a superblock has a posting exactly when one of its docs does, so the list of
which superblocks are occupied can be worked out from the doc ids the block level already stores. I stopped
storing it and kept only the superblock maxes (same packing as above):

| superblock size | without superblock positions | vs plain packing above |
|---|---:|---:|
| 32 docs | 2.96 GB | -242 MB (-7.5 %) |
| 64 docs | 2.86 GB | -164 MB (-5.4 %) |
| 128 docs | 2.77 GB | -107 MB (-3.7 %) |

It matched my prediction to the byte, since it just removes a known part. The catch is reading: to find superblock
j's max you need to know how many occupied superblocks come before j, which now means decoding the term's doc ids
first. So this is an upper bound on what sharing positions between the levels saves; a small count next to each
chunk header would fix the lookup, and I still have to measure what that costs.

I also put SIMDBP through the same benchmark, laid out the way your builder does it: one row per term per level,
one value per doc, 256-value groups. It came out exactly equal to my earlier estimate:

| superblock size | SIMDBP | best so far | ratio |
|---|---:|---:|---:|
| 32 docs | 39.19 GB | 2.96 GB | 0.076 x |
| 64 docs | 37.49 GB | 2.86 GB | 0.076 x |
| 128 docs | 36.44 GB | 2.77 GB | 0.076 x |

The doc level alone is 35.0 GB, because only about 18 % of the 256-doc groups have any posting and a group with
one posting still pays for all 256 slots. These are sizes only, and the other formats need more lookups per read,
so this isn't a speed claim.

I also tried your residual idea on top of that: each doc stores (its superblock max minus its value) instead of
the value, packed the same way (runs of 32, each at the width of its largest residual).

| superblock size | residuals | vs storing values |
|---|---:|---:|
| 32 docs | 2.89 GB | -68 MB (-2.3 %) |
| 64 docs | 2.81 GB | -42 MB (-1.5 %) |
| 128 docs | 2.75 GB | -19 MB (-0.7 %) |

It helps a bit, but about half of what I expected at 32 and 64. At least one doc per superblock gets residual 0,
but those zeros are spread out among other docs, and one small value under a big max still makes a big residual
that sets the width for its whole run of 32. Also, reading a doc's value now needs its superblock max first.
Next I want to try storing the few big values separately (exceptions), for both plain values and residuals.

Then I went after the doc ids, which were about 40 % of what's left and I hadn't touched yet. I swapped the
Elias-Fano doc ids for binary interpolative coding in blocks of 128 (basically PISA's block_interpolative): write
the middle doc id using only as many bits as its possible range needs, then do the same for each half. With BP
order, runs of neighboring docs end up costing 0 bits. Values stay as plain packed values, superblocks as before.

| superblock size | interpolative doc ids | vs Elias-Fano doc ids | vs residuals above |
|---|---:|---:|---:|
| 32 docs | 2.77 GB | -194 MB | -126 MB |
| 64 docs | 2.66 GB | -194 MB | -152 MB |
| 128 docs | 2.57 GB | -194 MB | -175 MB |

Doc ids go from about 6.1 to 5.0 bits each. Two caveats: my Elias-Fano is a simplified version, so part of the
gap might just be my version being weak, and interpolative decoding is known to be slow. There's also no
directory yet, so reading a superblock max means decoding the whole term's doc ids first. Sizes only.

I also tried your per-list codec choice: for each term, encode it in every format above and keep whichever is
smallest, plus a 1-byte tag. It saved basically nothing: 0.5 MB at 32, 0.15 MB at 64 and 0.03 MB at 128, out of
about 2.6 GB. So with these formats every term prefers the same one (interpolative doc ids), and the residual trick
never wins a whole term by itself. The way to get both gains is to put residual values and interpolative doc ids in
one format, which is next. This doesn't rule out choosing between really different codecs, only between my
variants, which mostly differ in one part.

Then I tried packing with exceptions on the doc-level values (PFOR / OptPFD style). Each run of 32 values picks
the width that gives the fewest bits, and the few values that don't fit are stored separately as (position in the
run, missing high bits). Everything else is the interpolative version above.

| superblock size | with exceptions | vs plain packed values |
|---|---:|---:|
| 32 docs | 2.72 GB | -47 MB (-1.7 %) |
| 64 docs | 2.61 GB | -47 MB (-1.8 %) |
| 128 docs | 2.53 GB | -47 MB (-1.8 %) |

Values go from about 7.36 to 7.11 bits, about half what I expected. Each exception costs 7-10 bits, so lowering a
run's width only pays when it has very few big values, and most runs have several. The bigger per-run header
(a byte instead of 4 bits) also eats about a third of the gain. Sizes only; decoding gets an extra patch step.

None of the formats above had a way to jump into the middle of a list, so I added one to the smallest and counted
its bytes. Every 128 doc ids get a 16-byte entry (last doc id, where the block starts, where its values start, how
many occupied superblocks come before it), plus a few offsets for the superblock maxes. With it, any single read
decodes at most one block of 128 doc ids instead of the whole term.

| superblock size | with directory | vs without | vs SIMDBP |
|---|---:|---:|---:|
| 32 docs | 2.92 GB | +195 MB (+7.2 %) | 0.074 x |
| 64 docs | 2.81 GB | +193 MB (+7.4 %) | 0.075 x |
| 128 docs | 2.72 GB | +192 MB (+7.6 %) | 0.075 x |

The directory is about 1 bit per posting. It's a simple version (plain 4-byte fields, one entry per block), so
sampling it should cut that a lot. This is still sizes only: reading a block now touches a bounded amount, but
interpolative decoding is slow and I haven't measured read cost.

This next one is the most interesting so far. I put your residual idea on top of the exceptions version: each doc
stores (its superblock max minus its value), packed with exactly the same runs-of-32-with-exceptions code.
Nothing else changed (same doc ids, same superblock maxes, no directory).

| superblock size | residuals + exceptions | vs exceptions on plain values | vs SIMDBP rows |
|---|---:|---:|---:|
| 32 docs | 2.57 GB | -153 MB (-5.6 %) | 0.066 x |
| 64 docs | 2.53 GB | -82 MB (-3.1 %) | 0.068 x |
| 128 docs | 2.50 GB | -26 MB (-1.0 %) | 0.069 x |

The two tricks help each other. With plain packing, residuals saved 68 / 42 / 19 MB; on top of exceptions they save
153 / 82 / 26 MB. My guess at why: residuals are mostly 0 or small with a few big ones (a small value under a big
max), and exceptions are made for exactly that shape, so a run of mostly-zero residuals can drop to 0-2 bits and
park the big ones as exceptions. Plain values don't have that shape. I haven't counted run widths yet to confirm
it. The catch is reading: a doc's value now needs its superblock max (and that superblock's position in the list)
first. A side effect I like: 32-doc superblocks now cost only about 68 MB more than 128-doc ones (it was 195 MB),
so the tighter bounds are almost free in space. Sizes only, BP order only.

A few more since then, same data, sizes only.

First, the residual version with the directory from above added. You can now fetch one superblock (its max and its
docs' values) without decoding the whole term.

| superblock size | residuals + exceptions + directory | cost of the directory | vs SIMDBP rows |
|---|---:|---:|---:|
| 32 docs | 2.76 GB | +195 MB (+7.6 %) | 0.071 x |
| 64 docs | 2.73 GB | +193 MB (+7.6 %) | 0.073 x |
| 128 docs | 2.69 GB | +192 MB (+7.7 %) | 0.074 x |

There's a catch I hadn't thought about before. Search reads all the superblock maxes of a term first, and this
directory doesn't help with that, because which superblock each max belongs to is only known from the doc ids. Storing
the superblock positions again fixes that. I built it, and the numbers are further down.

Second, clipping (Mackenzie et al.). I cut each list at value 64: one list has every doc with its value capped at 64,
the other has only the docs above 64 and the extra amount. It's 399 MB bigger than not cutting, at every superblock
size (3.01 GB vs 2.61 GB at 64 docs, no directory on either). About 22 % of docs are above 64, and their doc ids get
stored twice. Cutting at 128 instead loses only 80 MB, since only about 4 % of docs are above it, but it's still a
loss. I know the paper is about speed and not size, so this only says that storing two separate lists doesn't save space.

Third, alternating dense and sparse stretches with no bit-packing: one byte per doc where docs are dense, plain
(position, value) entries of 3 bytes where they're sparse, with the boundaries picked to minimize bytes. It's 4.39 GB
at 64 docs, so 0.117 x the SIMDBP rows but about 1.4 x the Elias-Fano version. I haven't read the preprint you
pointed to yet, so this is only in its style. I then bit-packed the sparse parts (gaps and values in runs of 32, and
the boundaries picked again to match). That brings it to 3.30 GB at 64 docs, 25 % smaller, but still about 5 % bigger
than the Elias-Fano version.

One more, going back to the catch above about reading all the superblock maxes. I tried a Roaring-style layout: each
occupied superblock stores its docs as a short list of positions or as a bitmap, whichever is smaller, and superblock
numbers, maxes and doc counts are kept separately. Search can read all the maxes of a term without touching the docs,
and it can also fetch one superblock directly. Values are plain bytes for now.

| superblock size | list or bitmap per superblock | vs Elias-Fano (no directory) | vs SIMDBP rows |
|---|---:|---:|---:|
| 32 docs | 3.80 GB | +456 MB (+13.6 %) | 0.097 x |
| 64 docs | 3.46 GB | +303 MB (+9.6 %) | 0.092 x |
| 128 docs | 3.20 GB | +197 MB (+6.6 %) | 0.088 x |

The extra space is all doc positions, counts and superblock numbers, since both store plain value bytes. It's also 27 %
bigger than residuals + exceptions + directory at 64 docs, but that one has to decode a term's doc ids to read all its
maxes. Sizes only, I haven't measured how fast any of these reads are.

So I fixed that one too. I took residuals + exceptions + directory and also stored which superblocks are occupied, as
one interpolative-coded list per term. Now all the superblock maxes can be read without touching the doc ids.

| superblock size | with superblock positions stored | cost of storing them | vs list or bitmap | vs SIMDBP rows |
|---|---:|---:|---:|---:|
| 32 docs | 2.97 GB | +203 MB (+7.3 %) | -834 MB | 0.076 x |
| 64 docs | 2.86 GB | +137 MB (+5.0 %) | -592 MB | 0.076 x |
| 128 docs | 2.78 GB | +89 MB (+3.3 %) | -418 MB | 0.076 x |

When I built it, it was the smallest layout where the bytes allow both reads (the mask tree further down is now smaller at 32 and 64 docs). The list or bitmap version could still be the better
one in practice, since it's plain bytes and this one has to decode interpolative codes and exceptions. I need to
measure reads before picking.

Two more checks on the version with interpolative doc ids and exceptions on plain values (2.61 GB at 64 docs).

Interpolative coding is known to be slow, so I swapped it for OptPFD: gaps between doc ids, packed at one width per 128,
with the few big gaps stored separately. That costs 155 MB more (0.83 bits per posting) at every superblock size, so
2.77 GB at 64 docs, or 0.074 x the SIMDBP rows. My OptPFD wastes some header and padding bytes, so a tighter one should
cost less. I haven't timed either one, so I don't know yet if it's worth it.

I also wanted to know how much the packed values waste, so I gave each term its own Huffman code. It saves 66 MB over
exceptions on plain values (0.35 bits per value), which is less than I expected. Your residual idea with exceptions
still beats it at 32 and 64 docs (by 87 and 15 MB), and Huffman wins by 40 MB at 128. It's only a reference, since you
have to decode a term's values from the start. I haven't tried Huffman on the residuals.

I also have a first look at speed now. I replay the reads that search does for the 6,980 dev queries (all superblock maxes of
each term, then the superblocks that get picked) and time only the decoding. It's not end-to-end search: no top-k, no
superblock selection, and the query terms that search drops are left out. All at 64/1, median time per query:

| layout | size | k = 1000 | k = 10 |
|---|---:|---:|---:|
| SIMDBP rows | 37.49 GB | 425 us | 260 us |
| dense/sparse groups, directory entry only for non-empty groups | 4.53 GB | 357 us (0.84 x) | 195 us (0.75 x) |
| dense/sparse groups for superblock maxes, list or bitmap for docs | 3.65 GB | 465 us (1.09 x) | 245 us (0.94 x) |
| list or bitmap, busiest 5 % of terms as dense/sparse groups | 3.83 GB | 433 us (1.02 x) | 253 us (0.97 x) |
| list or bitmap, busiest 1 % of terms as dense/sparse groups | 3.56 GB | 549 us (1.29 x) | 349 us (1.34 x) |
| list or bitmap per superblock, simple reader | 3.46 GB | 695 us (1.63 x) | 468 us (1.80 x) |
| list or bitmap per superblock, AVX2 reader | 3.46 GB | 326 us (0.77 x) | 181 us (0.69 x) |
| list or bitmap, values bit-packed, simple reader | 3.19 GB | 748 us (1.76 x) | 491 us (1.89 x) |
| list or bitmap, values split into low 4 bits and high bits, AVX2 reader | 3.20 GB | 396 us (0.93 x) | 210 us (0.81 x) |
| same split, no value stored when a superblock has one doc, AVX2 reader | 3.09 GB | 397 us (0.93 x) | 211 us (0.81 x) |
| list or bitmap, residuals below the superblock max, simple reader for docs | 3.12 GB | 637 us (1.50 x) | 321 us (1.23 x) |
| list or bitmap, residuals below the superblock max, AVX2 reader | 3.12 GB | 436 us (1.02 x) | 237 us (0.91 x) |
| blocks of 128 postings, skip entries, no exceptions | 3.65 GB | 708 us (1.67 x) | 305 us (1.17 x) |
| blocks of 128 postings, skip entries, with exceptions | 3.25 GB | 787 us (1.85 x) | 330 us (1.27 x) |
| same blocks, doc id gaps in Simple16 | 3.19 GB | 1169 us (2.75 x) | 456 us (1.75 x) |
| same blocks, doc id gaps in my version of QMX | 3.44 GB | 876 us (2.06 x) | 360 us (1.38 x) |
| dense/sparse groups as in the second row, no stored offsets | 4.15 GB | 345 us (0.81 x) | 183 us (0.70 x) |
| tree of bit masks for doc ids, same value split | 2.83 GB | 554 us (1.30 x) | 299 us (1.15 x) |
| per term, the smaller of the 3.09 GB one and blocks with exceptions | 3.08 GB | 424 us (1.00 x) | 217 us (0.83 x) |
| alternating dense and sparse stretches, no packing | 4.39 GB | 786 us (1.85 x) | 369 us (1.42 x) |
| alternating stretches, sparse part bit-packed | 3.44 GB | 1026 us (2.41 x) | 445 us (1.71 x) |

The main thing I learned is that the reader mattered more than the layout. List or bitmap looked too slow at first, but the same
bytes with an AVX2 reader take less than half the time, so at 3.46 GB it fits in +10% easily. I
haven't tuned the other readers as much, so I wouldn't say yet that it's faster than the others in general. It also makes the
versions that store busy terms differently pointless for now, since it's smaller and faster than the 5 % one.

The bit-packed row stores each superblock's values at the bit width of the superblock max. No value can be bigger than the max, so
I don't have to store a width. That takes values from 8 to 6.6 bits and saves 264 MB. It's too slow with the simple reader.

Then I tried your high/low split on top of that. The low 4 bits of each value sit in one place and the high bits in another, and the
superblock max tells you how many high bits there are (0 to 4). It's about the same size as the packed one (9 MB more), and with an
AVX2 reader it fits at 3.20 GB. I haven't written an AVX2 reader for the plain
packed version, so I can't say yet that the split itself is what makes it fast.

When a superblock has only one doc, its value is the superblock max, so there's no need to store it. Leaving those out of the split
version saves 115 MB at 64 docs (170 at 32, 76 at 128) and costs no time I can measure. That gives 3.09 GB, 0.082 x the SIMDBP rows,
and it's now the smallest one I've timed that fits in +10%.

The next step down in size is a tree of bit masks. One byte says which of 8 children have anything in them, and only those children are
stored, from groups of superblocks down to single docs. You don't need superblock numbers or doc counts, since you can count the bits.
It's 2.83 GB at 64 docs, 8 % smaller than the 3.09 GB one (14 % smaller at 32 docs, but only 1 % at 128). It doesn't fit in +10% yet
at k = 1000 (1.30 x), and k = 10 is close (1.15 x). I think the reason is that my reader has to add up all the counts before the superblock it
wants, but I haven't profiled it. I want to try a faster reader or a few stored running totals.

I also tried picking the smaller of two layouts for each term (the 3.09 GB one, or blocks of 128 with exceptions). It saves 0.1 %, so it's
not worth it for those two.

Your residual idea in this layout gives 3.12 GB, also without those single values. So here it's 38 MB bigger than the split version.
Residuals need a stored bit width per superblock, while plain values can use the superblock max as their width for free, and the stored
widths cost more than the residuals save. With an AVX2 reader it does fit in +10%, it's just bigger and a bit slower. Residuals still win
in the layout with exceptions further up.

I also timed the alternating dense and sparse stretches, after changing the headers so you can binary search them. Both versions miss
+10% by a lot. This is my own version from a short description, I still haven't read the preprint, and I haven't profiled or tuned the
readers, so it doesn't say the idea is slow. Even with a faster reader they'd be bigger than the 3.09 GB one, so I'm leaving them for now.

For the dense/sparse groups, the stored offset of each group wasn't needed, since the group's type byte already gives its length.
Dropping the offsets saves 383 MB (8.5 %) and I can't measure any slowdown. The list or bitmap version is still smaller.

The first two "blocks of 128 postings" rows are my attempt at an inverted index: doc id gaps and values in blocks of 128. Exceptions bring it from 3.65 to 3.25 GB.
0.63 GB of that is my superblock level, so the doc part alone is 2.62 GB. The times are for reading one superblock at a time, which isn't
how you'd search an inverted index, so please don't read them as inverted index speed.

I also tried two codecs from your list there, Simple16 and QMX, only on the doc id gaps so the gap codec is the main thing that changes. Simple16
saves 62 MB over exceptions (12 MB of that is a shorter skip entry). QMX costs 194 MB more. I wrote QMX from the idea in the paper and
didn't check it against the author's code, and my version wastes some bytes at the end of each block, so real QMX could be smaller. Neither
gets close to +10% here, since every read still decodes a whole block of 128. My Simple16 reader has no SIMD, so don't compare those two on speed.

The really small versions above (interpolative doc ids and
exceptions) are far too slow for this: the 2.86 GB one takes about 2,500 us at k = 1000.

Question: your ~5.5-6 GB figure for 64/1, which layout was that? I guessed the dense/sparse hybrid with a directory, so
I built my version of it, and it comes out at 6.94 GB at 64/1. About half of its doc level is directory, mostly for
empty groups. That's bigger than your number, so you probably had something else in mind. If you tell me which one
I'll compare against that too, since nobody would use dense SIMDBP rows at block size 1.
