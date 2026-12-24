# RAINY RECOVER LAB
Offline portable data recovery and SSD/NAND research platform.

**Status:** Experimental read-only Rust CLI. The platform features below are roadmap items.

- Windows x64 portable ZIP; no installer.
- Read-only acquisition, filesystem recovery, carving, RAID and file repair.
- Separate experimental SSD/NAND laboratory and future Linux live USB.
- Physically erased NAND recovery is not a supported capability.

[Engineering master plan](docs/MASTER_PLAN.md) | [Safety policy](docs/SAFETY_POLICY.md) | [Acceptance tests](docs/ACCEPTANCE_TESTS.md)

## Image analysis

Build with `cargo build --release`, run `cargo test` and use `rainy-recover --help`.
Only use authorized regular files. No physical disk acquisition or file export.

- `rainy-recover IMAGE` streams signature candidates. See --help for identification, preview and diagnostic options.
- `rainy-recover --geometry VOLUME_IMAGE` probes FAT32, exFAT, NTFS and ext4 at volume start.
- `rainy-recover --fat32-deleted VOLUME_IMAGE` lists deleted short directory records under live folders as TSV. Insert an extension before the image (e.g. `--fat32-deleted jpg card.img`) to filter by extension, independent of case.
- `rainy-recover --verify JPEG|PNG|ZIP OFFSET IMAGE` checks extent boundaries (16 MiB limit) and reads the selected bytes into a discard sink. This does not guarantee decodability.
- `rainy-recover --diagnose zip FILE` reports verified stored entries and Office classification hints.

FAT32 input must start at the boot sector. Paths are current parent aliases, not original long names. The deleted first byte is displayed as ?, unsafe bytes as %HH. Offsets point to directory entries, not file data. Neither extensions nor clusters guarantee surviving content. Deleted folders and orphan chains are not traversed. Output may be partial on nonzero exit (invalid chain, read failure or limits of 32 levels, 8192 directories, 65536 clusters, 64 MiB directory data or 100000 results). Never use displayed names as output paths.

License selection pending.
