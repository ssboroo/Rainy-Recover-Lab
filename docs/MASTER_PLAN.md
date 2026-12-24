# RAINY RECOVER LAB — Engineering master plan
Date: 2026-12-24 | Status: proposed, not implemented

## Mission
Build a trustworthy offline portable recovery suite, Windows x64 first, with a separate Linux live USB and experimental NAND laboratory. Compete through verified recovery quality, source safety, transparent evidence and low resource use, not feature counts. Never claim recovery of physically erased NAND or missing encryption keys.

## Non-negotiable safety
Open source devices read-only; no format, repair-in-place, TRIM, sanitize, firmware flashing or arbitrary passthrough. Resolve physical device identity including partitions, mount points, junctions and aliases; reject output, executable, cache, session and temporary paths on source devices. Fail closed if identity is ambiguous. OS background writes and SSD internal GC cannot be prevented by a Windows app; recommend offline acquisition and appropriate hardware write blockers. Do not automatically mount source volumes. Image failing media first, with bounded retries, timeouts, resumable bad-block map and stop controls. Never run destructive tests on real user media. Privileged broker exposes only allowlisted read operations; UI unprivileged. No telemetry or network by default. User-owned or authorized media only.

## Architecture
Rust workspace: device-io, imaging, partition, filesystem, carving, validation, raid, case-db, reports, ssd-diagnostics, nand-research, cli. Tauri 2 + Svelte UI, SQLite case index, bounded worker queues, checked 64-bit offsets, cancellation and resume, streaming reads. Separate privileged Windows broker and sandboxed parsers. Portable ZIP, no installer/service/registry configuration. Use existing WebView2 or separately bundled fixed runtime; redirect WebView data to safe destination. Windows x64 first; Linux live image later, ARM64 after tests. No Python/Node installation required at runtime.

## Milestones (estimates for one engineer; research may take longer)
| Release | Scope | Exit gate | Weeks |
|---|---|---|---|
| 0.1 | Image-only CLI, synthetic fixtures, safety policy | Exact hashes, malformed input tests | 2–3 |
| 0.2 | Windows read-only acquisition, device identity, resumable imaging | Zero source writes in controlled tests, fault injection | 4–6 |
| 0.3 | GPT/MBR, NTFS MFT/runlists, FAT/exFAT undelete | Ground-truth file hashes and names | 4–6 |
| 0.4 | Streaming signature carving, validators, preview, export | Precision/recall per format, fragmented files labeled | 4–6 |
| 0.5 | Portable desktop, session resume, search/filter, reports | Clean VM offline smoke test, no source writes | 4–6 |
| 0.6 | SSD diagnostics, VSS, journal and residual scan | TRIM support vs observed reads clearly distinguished | 4–6 |
| 0.7 | RAID 0/1/5/6/10, virtual images, EXT4 | Missing disk and parity fixture tests | 6–10 |
| 1.0 | Stable Windows portable release | Independent safety review, regression suite, signed release | 4–6 |
| LAB alpha | NAND dump import, OOB, geometry, ECC, FTL simulator | Reproducible known-ground-truth experiments | 12+ |
| LAB beta | Documented hardware adapters, controller-specific profiles | Per-model hardware validation, no unsupported claims | Research dependent |

## Recovery algorithms
Metadata-first: parse redundant boot sectors, GPT CRC, MFT mirrors, directory records, allocation bitmaps, runlists, sparse/compressed streams and deleted records. Track provenance per extent. Deep scan: streaming multi-pattern signatures with boundary overlap; format-aware end detection, size caps, deduplication, structural validation, fragmentation heuristics. Preserve original filenames when evidenced; never invent them. Export recovered files only to separate verified physical media. Classify exact/validated/partial/inferred/unrecoverable; exact requires known reference hash. Repair copies only; retain originals and missing-byte maps. RAID reconstruct virtually, never write members. BitLocker/EFS/APFS encrypted data requires authorized keys.

## SSD/NAND research
Distinguish host TRIM setting, deallocation capability, observed zero reads, stale mappings and actual physical erase. Standard NVMe reads cannot access unmapped NAND. Use FEMU/OpenSSD simulations to model TRIM, GC, wear leveling, FTL journals, power loss. Import authorized raw dumps from external hardware; reconstruct geometry, interleave, OOB, scrambling and ECC only for validated profiles. LDPC needs code parameters and suitable read information. Evaluate analog read-threshold research only on sacrificial chips; no promise of erased data recovery. Controller profiles record exact model, firmware, acquisition method, evidence, limitations and confidence. No universal controller bypass. AI optional only after deterministic baseline: byte classification and fragment ranking, held-out datasets, calibrated scores, no fabricated bytes presented as recovered.

## Benchmark and release gates
Generate deterministic synthetic images with manifest, SHA-256 and expected extents; use public forensic corpora subject to license (NIST CFReDS, Digital Corpora). Cover deletion, quick format, fragmentation, corruption, 512e/4Kn, >2 TiB offsets, bad sectors, interrupted reads, TRIM simulation, RAID degraded arrays and malformed files. Measure byte-exact recovery rate, file precision/recall, false positives, throughput, peak RSS, source write count, resume correctness and crash rate. Publish per-case results, hardware, OS, commit and baseline comparisons (TestDisk/PhotoRec, Sleuth Kit; commercial tools only when licensed). Targets: zero application source writes, 100% exact recovery on supported deterministic intact fixtures, no silent corruption, bounded memory <=512 MiB for CLI streaming scan excluding OS cache, throughput >=70% of sequential read baseline for simple imaging on healthy media. No universal recovery percentage. Fuzz parsers, cargo fmt/clippy/test, dependency audit, SBOM, signed checksums, clean VM offline tests. No release if safety gates fail.

## Technology candidates (verify license/version before adoption)
Rust/Tauri/Svelte, windows-rs, rayon, rusqlite, aho-corasick, sha2, blake3, cargo-fuzz. Reference: https://github.com/sleuthkit/sleuthkit ; https://github.com/cgsecurity/testdisk ; https://github.com/Lazza/RecuperaBit ; https://github.com/ColinFinck/ntfs ; https://www.gnu.org/software/ddrescue/ ; https://github.com/MoatLab/FEMU ; https://github.com/Cosmos-OpenSSD/Cosmos-plus-OpenSSD ; https://github.com/linux-nvme/libnvme ; https://github.com/smartmontools/smartmontools . These are candidates, not verified integrations. Record version, license, provenance, maintenance, platform and benchmark in technology radar. No GPL incorporation into proprietary distribution without compliance review. Repository license remains undecided pending owner choice.

## Delivery
RAINY-Recover-Lab-Windows-x64-Portable.zip, optional fixed-runtime ZIP, SHA256SUMS, SBOM, release notes, supported-format matrix, benchmark report. Later Linux live USB ISO with automount disabled. No installer. Separate research packages from stable product. All repository technical documentation in English; UI English/Mongolian. First task: image-only CLI and deterministic fixture tests, then read-only acquisition. No claim of implementation until CI and real tests pass.
