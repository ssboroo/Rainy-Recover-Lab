# RAINY RECOVER LAB
Offline portable data recovery and SSD/NAND research platform.

**Status:** Experimental Rust CLI with read-only input. The platform features below are roadmap items.

- Windows x64 portable ZIP; no installer.
- Read-only acquisition, filesystem recovery, carving, RAID and file repair.
- Separate experimental SSD/NAND laboratory and future Linux live USB.
- Physically erased NAND recovery is not a supported capability.

[Engineering master plan](docs/MASTER_PLAN.md) | [Safety policy](docs/SAFETY_POLICY.md) | [Acceptance tests](docs/ACCEPTANCE_TESTS.md)

## Image analysis

Build with `cargo build --release`, run `cargo test` and use `rainy-recover --help`.
Only use authorized regular files. No physical disk acquisition. Candidate export is experimental on Windows x64.

- `rainy-recover IMAGE` streams signature candidates. See --help for identification, preview and diagnostic options.
- `rainy-recover --geometry VOLUME_IMAGE` probes FAT32, exFAT, NTFS and ext4 at volume start.
- `rainy-recover --fat32-deleted VOLUME_IMAGE` lists deleted short directory records under live folders as TSV. Insert an extension before the image (e.g. `--fat32-deleted jpg card.img`) to filter by extension, independent of case.
- `rainy-recover --verify JPEG|PNG|ZIP OFFSET IMAGE` checks extent boundaries (4 GiB limit) and reads the selected bytes into a discard sink. This does not guarantee decodability.
- `rainy-recover --diagnose zip FILE` reports verified stored entries and Office classification hints.

FAT32 input must start at the boot sector. Paths are current parent aliases, not original long names. The deleted first byte is displayed as ?, unsafe bytes as %HH. Offsets point to directory entries, not file data. Neither extensions nor clusters guarantee surviving content. Deleted folders and orphan chains are not traversed. Output may be partial on nonzero exit (invalid chain, read failure or limits of 32 levels, 8192 directories, 65536 clusters, 64 MiB directory data or 100000 results). Never use displayed names as output paths.

License selection pending.

## NTFS and exFAT deleted-file index

Run `rainy-recover --deleted volume.img` or `rainy-recover --deleted jpg volume.img`.
The optional filter is a case-insensitive ASCII extension without a dot. Output is TSV with filesystem, extension, parent path, deleted filename and MFT record number (NTFS) or first cluster (exFAT). A parent path is current directory evidence, not a guarantee of the historical path. A question mark means unresolved. Names are display data only. No content recovery or allocation check is implied.

- NTFS follows non-sparse MFT runs within one base DATA attribute, up to 512 MiB and 65,536 retained names/directories. Fixups and parent sequence numbers are checked. Multiple directory aliases, missing ancestors and cycles are left unresolved. Attribute lists are unsupported.
- exFAT follows active FAT links and contiguous live directories, validating entry-set checksums. Limits include 64 MiB of directory reads, 32 MiB per directory and 32 levels. Deleted folders are not followed.
- Both readers require a volume starting at byte zero. Invalid records may be skipped. A nonzero exit means output may be partial. The TSV budget is 32 MiB.

## Experimental Windows x64 candidate export

Run `rainy-recover --export JPEG 4096 E: backup.img` with the **decimal** offset from a scan result and a separate writable destination drive. The command accepts contiguous JPEG, PNG and classic ZIP candidates up to 4 GiB. Automatic scans still limit work to 16 MiB per hit. For a larger hit reported as extent-unverified, use --verify first. A failed check may also indicate damaged or unsupported data. The export command denies concurrent Windows writers, checks the candidate, streams it to a new file in the destination root in 64 KiB blocks, syncs it, compares all bytes with the source and rechecks the destination boundaries before publishing (for example, `Rainy-0000000000001000.jpeg`). Never supply directory-entry offsets, record IDs or cluster numbers as file offsets.

The tool requires distinct Windows disk numbers for single-extent volumes and a supported storage bus. Unknown mappings, unsupported platforms, denied metadata queries and existing filenames fail closed. Keep devices connected. Use independent local disks without storage virtualization or shared backing. Interrupted writes may leave a .partial file. Filename and directory reconstruction, fragmented export and guarantees of decodability are outside this command. Do not open untrusted output automatically. Real hardware acceptance testing is pending.

## Large disk images (including 8 TB)

Use a regular, unchanged image of an authorized disk. No direct physical drive access.
These commands discover signature starts sequentially without seeking to check every hit:

- `rainy-recover --scan-large backup.img` scans the full image.
- `rainy-recover --scan-range 7998926258176 1073741824 backup.img` scans the last GiB of an exactly 8,000,000,000,000-byte image. Ranges are decimal byte start and length. Up to 15 extra bytes are read to complete signatures starting within the range.
- `rainy-recover --resume TOKEN backup.img` continues to the original exclusive end. Copy TOKEN from the last complete checkpoint line, or the begin line of an interrupted segment. No automatic session file is created.

Output is TSV. Retain found rows only after the corresponding checkpoint or complete line. Discard uncommitted rows before restarting. Save output only on a separate safe disk. Each segment covers at most 256 MiB. A failed read stops the scan without committing that segment. Resume checks path hash, size and modification time, not file contents. Use the same binary and immutable image. No bad sectors are filled or skipped.

Use --verify on individual JPEG, PNG or ZIP offsets before export. Image capacity and individual candidate limits differ. The 4 GiB candidate limit remains. Synthetic tests exercise the end of 8 TB and 8 TiB images, not full physical media.
