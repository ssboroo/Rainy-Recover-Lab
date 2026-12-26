# Unknown files and repair

Recover filesystem-described extents regardless of extension or signature. Preserve original metadata and bytes. Unknown raw regions without reliable boundaries are evidence fragments, not complete files; export only explicitly selected ranges after destination safety checks. Use .bin for unknown types, retain alternative classifications and confidence. Detect internal signatures, container structures, metadata and footer evidence; do not force a type based on entropy alone.

Repair on a separate copy only. Preserve original recovered bytes, record offsets, hashes and provenance. Separate exact recovered data, deterministic reconstructed metadata, inferred bytes and missing regions. Never silently replace missing original data.

## Implemented repair export

`--repair-preview` and `--repair-export` operate on a copy. The source file or image is opened read-only. `--repair-export KIND FILE CHECK` prints status, SHA-256 and diagnostics without writing. On Windows x64, replace `CHECK` with a separate destination drive to publish the repaired bytes with read-back verification. `--repair-export KIND OFFSET CHECK IMAGE` repairs a candidate window from a disk image.

Supported repair copies:

- JPEG: strip trailing bytes after EOI, restore a missing EOI, and close a truncated marker stream when a frame and scan are present.
- PNG: restore the signature when IHDR is present, recompute chunk CRCs, drop a truncated tail chunk, strip bytes after IEND, and append IEND when IHDR and IDAT survive.
- ZIP / DOCX / XLSX / PPTX: rebuild the central directory and EOCD from local headers with explicit sizes, preserving safe entry names. Office packages must still contain `[Content_Types].xml` and the matching document part.
- PDF: rebuild a classic xref table, trailer, `startxref` and `%%EOF` from discovered `obj` offsets when the original trailer is missing or truncated.
- SQLite: keep the header page, copy intact B-tree pages, zero pages whose type byte is not a recognized B-tree/overflow/freelist value, trim trailing bytes and update the page count.
- MP4/MOV: keep complete top-level boxes with consistent sizes and drop a truncated trailing atom.

`--diagnose` remains a read-only structural report. Repair never claims pixel, sample or document decode success. Unknown formats stay exportable as raw evidence when an extent is known. No claim of recovery of physically erased NAND.

Acceptance: original unchanged, known fixture byte comparison, malformed and truncated inputs, repair provenance, structural validation of repaired output, explicit partial status.
