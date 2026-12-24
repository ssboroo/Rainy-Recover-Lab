# Unknown files and repair

Recover filesystem-described extents regardless of extension or signature. Preserve original metadata and bytes. Unknown raw regions without reliable boundaries are evidence fragments, not complete files; export only explicitly selected ranges after destination safety checks. Use .bin for unknown types, retain alternative classifications and confidence. Detect internal signatures, container structures, metadata and footer evidence; do not force a type based on entropy alone.

Repair on a separate copy only. Preserve original recovered bytes, record offsets, hashes and provenance. Separate exact recovered data, deterministic reconstructed metadata, inferred bytes and missing regions. Never silently replace missing original data.

Priorities: PNG chunk salvage and CRC diagnostics; JPEG marker and decoder salvage; ZIP local entry salvage with CRC verification; Office container repair; PDF object/xref reconstruction; MP4/MOV atom inspection and reference-assisted metadata reconstruction; SQLite page salvage. All decoders sandboxed and resource bounded. No macro execution. Unknown and unsupported formats remain exportable as raw evidence when extent is known. No claim of recovery of physically erased NAND.

Acceptance: original unchanged, known fixture byte comparison, malformed and truncated inputs, repair provenance, output decoder validation, explicit partial status. Current status: requirements only; repair engines and unknown extent export not implemented.
