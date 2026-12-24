# Performance architecture
Status: proposed; targets are not measured.

## Search modes
Quick: filesystem metadata. Smart: metadata plus prioritized extents, with explicit coverage. Deep: all readable logical sectors. Ultra: structural validation and bounded fragment reconstruction. Flash Lab: separately validated SSD diagnostics and imported NAND dumps; no erased-data claims.

## Engine
Use Rust, streaming Aho-Corasick for fixed signatures (benchmark against scalar and SIMD alternatives), boundary overlap, checked offsets, bounded queues and backpressure. Separate sequential device reader from CPU workers; default one reader on HDD and benchmark adaptive queue depth on SSD. Avoid repeated disk passes by sharing scan buffers among detectors. Prioritize metadata, then unallocated extents, then remaining readable ranges for full coverage. Never silently skip ranges. Store results incrementally in a safe-destination SQLite index with batched transactions; paginate UI. Structural validators run on candidates only. Limit candidate sizes, fragment search budget and decompression. Optional local ML only after deterministic baseline; no GPU or model required for ordinary scan.

## Targets
CLI scan RSS <=128 MiB on ordinary fixtures; desktop idle <=200 MiB excluding OS shared runtime; core executable <=15 MiB; portable package with system WebView2 <=30 MiB. Bundled WebView2 package measured separately. Healthy sequential scan >=70% of measured raw sequential read baseline on representative workloads. No source writes. These are engineering targets, not guarantees.

## Gates
Benchmark HDD/SATA SSD/NVMe separately; report device, OS, image size, signatures, throughput, RSS, precision/recall, exact hashes and coverage. Test short reads, boundary matches, duplicate suppression, cancellation, corrupt inputs, dense false positives and >2 TiB offsets. Compare optimized scanner against scalar reference on randomized fixtures. Reject any optimization that changes expected matches or loses coverage. Run CI before advancing. Keep source read-only; all caches and indexes on verified separate media.
