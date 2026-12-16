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

Next I want to measure your SIMDBP layout in the same benchmark so the comparison is apples to apples. My earlier
SIMDBP number at 64/1 (about 37.5 GB) was an estimate.
