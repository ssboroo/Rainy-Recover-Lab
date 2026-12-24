# RAINY RECOVER LAB
Offline portable data recovery and SSD/NAND research platform.

**Status:** Experimental Rust CLI. Regular files only. No physical device acquisition or export.

- Windows x64 portable ZIP; no installer.
- Read-only acquisition, filesystem recovery, carving, RAID and file repair.
- Separate experimental SSD/NAND laboratory and future Linux live USB.
- Physically erased NAND recovery is not a supported capability.

[Engineering master plan](docs/MASTER_PLAN.md) | [Safety policy](docs/SAFETY_POLICY.md) | [Acceptance tests](docs/ACCEPTANCE_TESTS.md)

## Read-only commands

Run `cargo test --all-targets` and `cargo build --release`. Use decimal byte offsets.

- `rainy-recover IMAGE` streams signature candidates and checks selected extents.
- `rainy-recover --geometry VOLUME_IMAGE` probes FAT32, exFAT, NTFS and ext4 at volume start. None means no supported geometry was recognized.
- `rainy-recover --preview OFFSET LENGTH IMAGE` prints up to 64 KiB of filtered text.
- `rainy-recover --inspect FORMAT FILE` takes pdf, zip (stored entries and Office hints), png, sqlite or video (MP4/MOV). PDF and ZIP inputs are limited to 32 MiB. PNG checks up to 32 MiB and 4096 chunks. Video checks up to 4096 atoms.
- `rainy-recover --verify KIND OFFSET IMAGE` checks a JPEG, PNG or ZIP extent (16 MiB limit), selects it in a candidate catalog and streams it to a discard sink. Readability does not establish decodability.

The library exposes additional extraction and repair primitives. The CLI does not write recovered files. Other capabilities above are roadmap items. License selection pending.
