# Live scan, preview and selected recovery

## Workflow
Select source, validate read-only access, choose scan mode, stream discoveries, preview during scan, finish scan, select candidates, choose separate physical destination, preflight, recover, verify and report.

## Streaming
Bounded event channel; batched UI updates; stable candidate IDs; virtualized list; incremental case index on safe destination. Scan reader has priority. Preview uses independent bounded read requests, cancellation, low priority and cache on safe destination only. On failing media preview from acquired image only. Never label a signature as recovered. States: discovered, header plausible, extent verified, decoded preview, partial, failed, exported, hash verified.

## Preview
Sandboxed image thumbnails; bounded text and hex; PDF/Office static rendering without macros, scripts or external network; audio/video bounded decode; archive metadata without extraction. No execution of recovered content. Limit memory, dimensions, decompression, CPU time; cancel on selection change. Missing data shown explicitly. No automatic AI fabrication.

## Export
Require completed scan for normal batch export. Freeze selected IDs and extents. Resolve destination to physical devices, reject source overlap, unknown topology, symlinks/reparse points and unsafe paths; check free space. Fail closed. For image sources also protect image backing volume. Create unique files exclusively; never overwrite. Write temporary output on destination, verify length and SHA-256, atomically publish without replacement; report partial/errors separately. Preserve original names where safe, sanitize traversal and reserved names. Cancellation removes only own incomplete outputs. Never write source. OS writes and SSD internal GC are outside app control; recommend hardware write blocker or live environment.

## Acceptance
Live events during scan, bounded queue, responsive cancellation, preview without scan cursor changes, corrupt preview isolation, no source writes, same physical disk rejection including different partitions, destination collision and traversal tests, insufficient space and interrupted export tests, exact fixture hashes. Measure preview latency, scan throughput impact and peak RSS. Portable UI uses system WebView2 or separately packaged runtime; all app caches on safe storage.

Status: specification only; no live UI, decoder, or export implementation yet.
