# Rainy Recover Lab
Offline portable data recovery and SSD/NAND research platform.

**Status:** Windows x64 release candidate RC2 with a portable desktop and Rust engine. Physical sources are opened strictly read-only. Independent hardware lab validation remains pending.

- Windows x64 portable folder; no installer, no machine-wide .NET runtime.
- Read-only acquisition, filesystem recovery, carving, RAID and file repair.
- Separate experimental SSD/NAND laboratory and future Linux live USB.
- Physically erased NAND recovery is not a supported capability.

[Engineering master plan](docs/MASTER_PLAN.md) | [Safety policy](docs/SAFETY_POLICY.md) | [Acceptance tests](docs/ACCEPTANCE_TESTS.md) | [License](LICENSE)

## Windows desktop

Extract the whole portable ZIP onto a healthy drive to try the **Туршиж үзэх** button. At build time, DiscUtils creates and deletes a PNG on a disposable in-memory FAT32 volume. Rainy-Sample.img is that volume after deletion. The desktop uses its normal search, check, and preview commands. Export still requires a separate physical drive. The expected SHA-256 is in START-MN.txt. DiscUtils is used only to author test images.

NTFS quick search reads the MFT in bounded batches. If a media read fails, it isolates affected records, retains readable results and reports an incomplete scan. Allocation checks read only the relevant pages of the volume bitmap. A free cluster is not proof that the original contents survived.

[Windows build and user guide in Mongolian](WINDOWS-MN.md)

Download the **RainyRecoverLab-win-x64-portable** artifact (`RainyRecoverLab-Portable.exe`, optional `RainyRecoverLab-win-x64-portable.zip`, and `SHA256SUMS.txt`) from a successful Windows Actions run. Copy the single **RainyRecoverLab-Portable.exe** file to a USB drive or a working disk that is not the disk being recovered. Double-click it and accept the Administrator prompt. The self-contained WPF client extracts the embedded Rust engine to a private temp folder, checks its SHA-256, and deletes that folder on exit. The app keeps session state in memory and does not write settings to the registry, AppData, or the source disk.

1. **Нүүр** opens an IMG, RAW or DD image and lists available logical drives and physical disks. Use **Хайлт эхлүүлэх** on a drive card.
2. Quick search auto-detects NTFS, exFAT, FAT32, and ext4. Physical disks and images run `--partitions` first so GPT/MBR offset 0 is never scanned as a filesystem. **Гүн хайлт** is available on the results toolbar.
3. **Олдсон файлууд** groups results by original folder and type. Use Ctrl+F to search and Esc to clear the query. The table and 24-item card pages share the same selection and sorting. The first 25,000 rows are displayed. **Устгасан** filters filesystem records. **Шалгасан** means a successful extent check only.
4. Recover to another physical disk. Only newly published files identified in this batch are moved into the chosen folder. Reused files, conflicts and session records stay at the destination root. The banner reports files left there.
5. Desktop JSON v2 stores scan metadata including original names, parent paths and filesystem identifiers. Select the same source before loading. Path and length checks cannot distinguish substituted media with identical metadata. Legacy v1 signature sessions require a matching source path. Reopening results does not resume an interrupted scan.
6. **Зогсоох** ends the worker. Interrupted copies may leave `.partial` files. The session log is transient.

Light and dark themes apply to the current session. JPEG, PNG, GIF and BMP previews decode up to 4 MiB in a child process with a 6-second timeout and a 24 MP pixel limit. The engine reads the logical payload for filesystem records and reassembled fragments.

The preview process can inherit the application’s privileges. It is not a sandbox. The file inspector checks structure. `--repair-preview` reports a repair candidate; `--repair-export` writes a repaired copy only to `CHECK` or a separate Windows destination. No universal format support, RAID reconstruction or NAND access is included.

## Media error handling and batch selection

- `rainy-recover --list-disks` prints connected physical drives as TSV: `disk_number`, `device_path`, `size_bytes`, `sector_bytes`, `bus_type`, `removable`, `read_only`, `offline`, `model`, `drive_letters`. On Windows this probes `\\.\PhysicalDrive0`..`31` with read-only handles. If Administrator rights are missing, the command reports `access_denied` and asks to run as Administrator instead of crashing.
- `rainy-recover --disk-info 1` requests size, logical sector, offline and read-only flags. No sector contents are returned. The raw read test is ignored by default, checks both flags, and is limited to 8 MiB. Independent physical lab validation remains pending.
- `rainy-recover --image-disk SOURCE DEST_IMAGE [--mapfile PATH] [--sector 512|4096]` clones a physical drive or image into a raw file. When SOURCE is a physical disk or raw volume, DEST_IMAGE must live on a different physical disk. When SOURCE is a regular image file, DEST_IMAGE may be another path; the source file itself and existing destination files are never overwritten. Unreadable sectors are zero-filled in the destination only. A ddrescue-style mapfile records finished and bad ranges so an interrupted copy can resume without re-reading those sectors. SOURCE is never written.
- `rainy-recover --scan-resilient 512 backup.img` (or 4096) uses 64 KiB blocks. On selected media errors it isolates sectors and retries a failed sector once. TSV rows **bad** contain decimal start and length. Lost bytes are never synthesized and signatures cannot span gaps. The final status is **partial** if any gap remains. Stop after 16 consecutive or 4096 total missing sectors. Short reads and non-media errors abort. This mode does not support --resume. The operating system can delay a read.
- `rainy-recover --export-batch E: backup.img` reads up to 4096 distinct selections from standard input, one per line (e.g. `JPEG 4096` and `ZIP 900000`). End input with EOF. All syntax is validated before any output file is created. Existing files and invalid candidates are reported separately. Other errors stop the batch. Never use untrusted metadata as shell commands.

## Image analysis

Build with `cargo build --release`, run `cargo test` and use `rainy-recover --help`.
Use authorized media only. `IMAGE` may be a regular `.img`/`.raw`/`.dd` file or a read-only physical path (`\\.\PhysicalDriveN`, `\\.\X:`, `PhysicalDriveN`, `--disk N`, or `/dev/...`). Candidate export is experimental on Windows x64 and still requires a separate physical destination disk.

- `rainy-recover IMAGE` streams signature candidates. See --help for identification, preview and diagnostic options.
- `rainy-recover --partitions DISK_IMAGE` lists MBR (including extended) or GPT partitions after header and CRC checks.
- Prefix `--partition INDEX` or `--volume-offset START --volume-length LEN` to scan or recover inside one partition. Volume images that already start at byte 0 stay unchanged.
- `rainy-recover --geometry VOLUME_IMAGE` probes FAT32, exFAT, NTFS and ext4 at volume start.
- `rainy-recover --fat32-deleted VOLUME_IMAGE` lists deleted FAT32 files as TSV, preferring recovered long names and walking deleted or orphan directories when their clusters survive. Insert an extension before the image (e.g. `--fat32-deleted jpg card.img`) to filter by extension, independent of case.
- `rainy-recover --ext4-deleted VOLUME_IMAGE` lists deleted ext4 files with inode, size, deletion time, allocation status and reconstructed path. Recover one inode with `--ext4-recover INODE CHECK VOLUME_IMAGE`.
- `rainy-recover --verify KIND OFFSET IMAGE` checks extent boundaries (4 GiB limit) and reads the selected bytes into a discard sink. Supported kinds include JPEG, PNG, ZIP, WAV, WEBP, AVI, PDF, MP4, MOV, SQLITE, DOCX, XLSX, PPTX, GIF, BMP, TIFF, MP3 and FLAC. This does not guarantee decodability.
- `rainy-recover --smart-carve [512|4096] IMAGE` attempts automatic fragment reconstruction for PNG, JPEG, ZIP/OOXML, PDF and MP4/MOV and prints confidence plus the discovered map.
- `rainy-recover --threads N --progress-jsonl ...` runs chunked multi-threaded carving and writes throttled JSONL progress to stderr. `percent` and `eta_seconds` are `null` when total size is unknown.
- `rainy-recover --preview SOURCE --offset BYTES --length BYTES --json` returns a read-only hex/text/image preview slice.
- `rainy-recover --disk-health SOURCE --json` reports read-only health. Unknown SMART data returns `status: "unknown"` instead of crashing.
- `rainy-recover --save-session PATH` / `--load-session PATH` store and reopen scan findings without rescanning.
- `rainy-recover --reassemble KIND OFFSET CHECK IMAGE` reports one reconstructed map. On Windows x64, replace CHECK with a destination drive to export the assembled bytes.
- `rainy-recover --diagnose zip FILE` reports verified stored entries and Office classification hints.
- `rainy-recover --repair-export jpeg|png|zip|docx|xlsx|pptx|pdf|sqlite|mp4 FILE CHECK` repairs a copy and prints SHA-256 plus diagnostics. Source bytes stay unchanged.

For FAT32, use `--fat-chain ENTRY_OFFSET CHECK volume.img` to validate or `PREVIEW` to inspect the file. All active FAT copies must agree. For a multi-cluster PNG with a cleared chain, the engine checks adjacent free clusters, exact size and every chunk CRC. Recovery allows up to 1,048,576 clusters and 1,024 distinct extents.

FAT32 input must start at the boot sector or a selected partition window. Long names are recovered from LFN entries when the checksum or deleted sequence still matches. The deleted first short-name byte is displayed as ? when no long name survives. Offsets point to directory entries, not file data. Neither extensions nor clusters guarantee surviving content. Deleted folders are followed from surviving first clusters; orphan directory clusters are labeled `orphan/<cluster>/`. Output may be partial on nonzero exit (invalid chain, read failure or limits of 32 levels, 8192 directories, 65536 clusters, 64 MiB directory data or 100000 results). Never use displayed names as output paths.

This repository is commercial proprietary software. See [LICENSE](LICENSE) and [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).

## NTFS and exFAT deleted-file index

Run `rainy-recover --deleted volume.img` or `rainy-recover --deleted jpg volume.img`.
The optional filter is a case-insensitive ASCII extension without a dot. Output is TSV with filesystem, extension, parent path, deleted filename and MFT record number (NTFS) or first cluster (exFAT). A parent path is current directory evidence, not a guarantee of the historical path. A question mark means unresolved. Names are display data only.

Recover surviving deleted content with `rainy-recover --ntfs-recover RECORD CHECK volume.img`, `rainy-recover --exfat-recover FIRST_CLUSTER CHECK volume.img` or `rainy-recover --ext4-recover INODE CHECK volume.img`. Use `PREVIEW` instead of `CHECK` for a JSON preview of the logical stream. CHECK reports original names, size and integrity (`resident`, `free`, `allocated`, `unknown` or `partial`). `allocated` means those clusters are marked in use again and may have been overwritten. On Windows x64, replace CHECK with a destination drive such as `E:` to publish through the separate-disk export path with read-back verification. Incomplete chains are not exported.

- NTFS follows non-sparse MFT runs in batches up to 128 KiB. Record fixups are checked. The directory cache is limited to 48 MiB and the pending name buffer to 8 MiB. A damaged primary record can be read from the MFT mirror when available. Parent `$FILE_NAME` references rebuild nested paths, including deleted directories. Missing or reused ancestors are labeled `orphan/<record>/`. Deleted unnamed `$DATA` may be resident, non-resident or described by `$ATTRIBUTE_LIST` extension records. Compressed or encrypted streams are rejected. `--ntfs-journal` reads `$UsnJrnl:$J` USN_RECORD_V2/V3 deletion and rename history when that stream is present.
- exFAT follows active FAT links and contiguous directories, including deleted folders, validating entry-set checksums. Deleted files recover original names and both `NoFatChain` contiguous runs and FAT-chained allocations. Limits include 64 MiB of directory reads, 32 MiB per directory and 32 levels.
- ext4 listing walks group descriptors, inode tables, extent trees or classic direct/indirect maps, directory slack names and block bitmaps. Allocation is reported as `free`, `allocated`, `partial` or `unknown`.
- Readers accept a volume at byte zero or a selected partition window. Invalid records may be skipped. A nonzero exit means output may be partial. The TSV budget is 32 MiB.

## Experimental Windows x64 candidate export

Run `rainy-recover --export JPEG 4096 E: backup.img` with the **decimal** offset from a scan result and a separate writable destination drive. The command accepts contiguous validated candidates up to 4 GiB, including the original six formats plus PDF, MP4/MOV, SQLite, OOXML, GIF, BMP, TIFF, MP3 and FLAC. Automatic scans still limit work to 16 MiB per hit. For a larger hit reported as extent-unverified, use --verify first. A failed check may also indicate damaged or unsupported data. The export command denies concurrent Windows writers, checks the candidate, streams it to a new file in the destination root in 64 KiB blocks, syncs it, compares all bytes with the source and rechecks the destination boundaries before publishing (for example, `Rainy-0000000000001000.jpeg`). Never supply directory-entry offsets, record IDs or cluster numbers as file offsets.

The tool requires distinct Windows disk numbers for single-extent volumes and a supported storage bus. Unknown mappings, unsupported platforms, denied metadata queries and existing filenames fail closed. Keep devices connected. Use independent local disks without storage virtualization or shared backing. Interrupted writes may leave a .partial file. Filename and directory reconstruction, fragmented export and guarantees of decodability are outside this command. Do not open untrusted output automatically. Real hardware acceptance testing is pending.

## Large disk images (including 8 TB)

Use an unchanged image or a read-only physical source of an authorized disk.
These commands discover signature starts sequentially without seeking to check every hit:

- `rainy-recover --scan-large backup.img` scans the full image.
- `rainy-recover --scan-range 7998926258176 1073741824 backup.img` scans the last GiB of an exactly 8,000,000,000,000-byte image. Ranges are decimal byte start and length. Up to 15 extra bytes are read to complete signatures starting within the range.
- `rainy-recover --resume TOKEN backup.img` continues to the original exclusive end. Copy TOKEN from the last complete checkpoint line, or the begin line of an interrupted segment. No automatic session file is created.

Output is TSV. Retain found rows only after the corresponding checkpoint or complete line. Discard uncommitted rows before restarting. Save output only on a separate safe disk. Each segment covers at most 256 MiB. A failed read stops the scan without committing that segment. Resume checks path hash, size and modification time, not file contents. Use the same binary and immutable image. No bad sectors are filled or skipped.

Use --verify on individual validated offsets before export. Image capacity and individual candidate limits differ. The 4 GiB candidate limit remains. Synthetic tests exercise the end of 8 TB and 8 TiB images, not full physical media.

### Windows x64 candidate build (PowerShell, repository root)

```powershell
pwsh tools/build_portable_win64.ps1
```

Release GUI builds require the matching CLI. The embedded digest checks pairing, not publisher identity. CI exercises a mismatched engine, the GUI and synthetic images, then packages test evidence and checksums. Compare checksums against the trusted CI log. This unsigned candidate does not certify physical media acquisition or recovery on real hardware.
