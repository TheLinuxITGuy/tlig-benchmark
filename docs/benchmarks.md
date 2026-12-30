# Benchmarks

Every test has a fixed reference value that scores 1,000 points. The references were measured on a 2022 mobile processor with eight cores, its built in graphics and an NVMe drive. Twice the points means twice as fast.

- Each processor, memory and graphics test runs a short warm up and then five rounds of half a second. Disk tests run four rounds. The result is the median, so one hiccup doesn't change it.
- The score of a group is the geometric mean of its tests, and the total is the geometric mean of the five groups. No single test can carry the score.
- The total only appears when all five groups were run.
- The `±` value is half the gap between the best and the worst round. Above 10% something else was probably using the computer.
- References never change, so old results stay comparable. Version 0.2 has a new compression test with its own reference, and moved the other processor tests to a new compiler, so compare processor scores only with others from 0.2 or newer.

| Group | Test | Reference | What it does |
|---|---|---|---|
| CPU, one core and all cores | Integer | 3,600 and 26,500 Mnum/s | Finds prime numbers with a sieve that fits in the cache |
| | Floating point | 27 and 210 Msteps/s | Simulates planets pulling on each other |
| | Hashing | 2,200 and 31,000 MB/s | SHA-256, with the processor's own instructions if it has them |
| | Compression | 115 and 1,050 MB/s | Deflate on text like data |
| Memory | Read, write, copy | 40, 20 and 21 GB/s | Up to eight threads, on 512 MB in total, far more than the cache holds |
| | Latency | 133 ns | One core follows a random chain. Lower is better |
| Disk | Sequential write and read | 3,400 and 3,700 MB/s | A 1 GB file, bypassing the system's file cache where the file system allows it |
| | Random read and write | 19,000 and 34,000 IOPS | 4 KB blocks, one at a time |
| Graphics | Compute | 3,300 GFLOPS | Multiply and add in a Vulkan compute shader |
| | Memory copy | 39 GB/s | Copies between two buffers on the graphics card |

These tests are this project's own. Scores can't be compared with those of other programs.

## Fair results

Plug in the charger, pick the performance power profile, close other apps and let the computer cool down. The power profile, the governor and the starting temperature are saved with each result.

The disk test measures the disk that holds the folder you choose. Compression and encryption in the file system are part of the result.

## Without a window

```bash
tlig-benchmark --bench                       # everything
tlig-benchmark --bench cpu1,memory           # only some groups
tlig-benchmark --bench disk --folder /mnt/x  # another disk
tlig-benchmark --bench --json > result.json
```
