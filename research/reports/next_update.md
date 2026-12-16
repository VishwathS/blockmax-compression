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

Next I want to measure your SIMDBP layout in the same benchmark so the comparison is apples to apples. My earlier
SIMDBP number at 64/1 (about 37.5 GB) was an estimate.
