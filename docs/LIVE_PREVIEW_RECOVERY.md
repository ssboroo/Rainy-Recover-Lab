# Live scan, preview and selected recovery

## Workflow
Select source, validate read-only access, choose scan mode, stream discoveries, preview during scan, finish scan, select candidates, choose separate physical destination, preflight, recover, verify and report.

## Streaming
The CLI streams signature hits and then extent-checks candidates. The Windows desktop lists up to 4096 supported hits, previews JPEG/PNG through a bounded child process, and exports selected contiguous candidates. Never label a signature as recovered. States used by the engine: discovered, header plausible, extent verified, partial, failed, exported, hash verified.

## Preview
JPEG/PNG preview is bounded (16 MiB input, 24 MP, 6-second timeout). Hex and text preview are available for any image range. Preview does not execute recovered content.

## Validated carving
Checked export and `--verify` require structural extents, not magic bytes alone. In addition to JPEG, PNG, ZIP, WAV, WebP and AVI, the engine validates PDF (`%PDF-` plus `startxref`/`%%EOF`), MP4/MOV (`ftyp`/`mdat`/`moov` boxes), SQLite (header, page size and declared page count), OOXML packages (validated ZIP plus content-type classification), GIF, BMP, TIFF, MP3 and FLAC.

`--smart-carve [512|4096] IMAGE` searches PNG, JPEG, ZIP/OOXML, PDF and MP4/MOV hits and attempts automatic fragment reconstruction. `--reassemble KIND OFFSET CHECK IMAGE` reports confidence, integrity and the discovered fragment map. `CHECK` does not write. On Windows x64 a destination drive publishes through the existing separate-disk export path.

## Export
Require a verified candidate extent. Resolve destination to physical devices, reject source overlap, unknown topology and unsafe paths, and fail closed. Create unique files exclusively; never overwrite. Write a temporary output on the destination, verify length and bytes, then publish without replacement. Repair export uses the same separate-disk rule. Never write the source.

## Acceptance
Exact fixture hashes, malformed-input rejection, fragmented synthetic images, repair of truncated copies, no source writes, and same-volume export rejection on Windows. Portable UI uses the matching Rust engine. Physical acquisition remains disabled.
