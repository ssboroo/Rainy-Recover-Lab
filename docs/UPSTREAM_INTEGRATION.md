# Upstream integration register
2026-12-24. Baseline CI passed at 6bc4db5. No upstream code integrated yet.

| Candidate | Role | License status | Gate |
|---|---|---|---|
| https://github.com/terraseraph/sectorforge | Adaptive imaging | MIT per GitHub | Pin revision, audit read-only operations, fault tests |
| https://github.com/Cukkoo12/OpenRecover | NTFS/FAT/exFAT and portable reference | MIT per GitHub | Audit dependencies and parsers, compare fixtures |
| Unearth (crates.io) | Recovery engine candidate | Unverified | Verify crate source, license and benchmarks |
| https://github.com/nolaforensix/scalpel3-release | Fragment reconstruction research | NOASSERTION per GitHub | Research only pending exact license review |
| https://github.com/jupyterj0nes/evidencefs | Virtual images and VSS | AGPL-3.0 per GitHub | No incorporation pending licensing decision; independent implementation or compatible licensing |
| https://github.com/Luciftias/nvme-source-recovery | NTFS residual recovery research | NOASSERTION per GitHub | Research only; no controller bypass or physical erase claims |
| ONNX Runtime | Optional fragment classifier | Verify exact distribution | Optional CPU module after deterministic baseline |

Additional candidates pending verification: NullVeil, DriveRescue, Diamond Drill, Relume, SDRescue, Scour, TPT USB Rescue, NTFS Recover, SSD FTL Simulator, Nishesh. Do not import destructive or in-place repair functions.

Order: optimized scanner differential tests; safe imaging; filesystem metadata; structural carving; virtual images; fragment reconstruction; SSD diagnostics; optional ML. Each dependency requires pinned revision, license notices, transitive audit, size/RSS measurements, ground-truth fixture comparisons and safety tests. No source writes. No claims of integration until code and CI evidence exist.
