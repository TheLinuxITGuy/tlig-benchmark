# Recordings

The flight recorder writes `.tligtrace` files into `~/.local/share/tlig-benchmark/recordings/`. Each one is gzip compressed text: a header line, then one JSON line for each sample. You can read one without the app:

```bash
zcat "recording.tligtrace" | head -2
```

- **What is inside:** every sensor reading, and the busiest programs by CPU and memory with their names.
- **What is left out:** command lines, user names and file paths, because people share recordings.
- **If the computer crashes** while recording, everything up to about the last ten samples can still be opened. The app tells you that the file was cut short.
- **Without a window:** `tlig-benchmark --record 60` records for 60 seconds and prints the file name.

A value that couldn't be measured is stored as `null`, `"Unsupported"` or `{"Denied": "reason"}`. It is never stored as zero.
