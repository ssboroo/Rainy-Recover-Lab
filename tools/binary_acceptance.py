"""Exercise the release binary only on synthetic image files."""
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
import time

engine = Path(sys.argv[1]).resolve()
data = bytes(65533) + bytes([255,216,255,192,0,11,8,0,1,0,1,1,1,17,0,255,218,0,8,1,1,0,0,63,0,42,255,217]) + bytes(1048576)
digest = hashlib.sha256(data).hexdigest()
start = time.monotonic()
with tempfile.TemporaryDirectory() as folder:
    image = Path(folder) / "Сэргээх тест.img"
    image.write_bytes(data)

    def run(*args, success=True):
        proc = subprocess.run([engine, *args, image], capture_output=True, timeout=45, cwd=folder)
        if (proc.returncode == 0) != success or proc.returncode < 0 or proc.returncode > 99:
            raise RuntimeError((args, proc.returncode, proc.stderr[:300]))
        if image.read_bytes() != data or list(Path(folder).iterdir()) != [image]:
            raise RuntimeError("Source or directory changed")
        return proc.stdout.decode()

    for sector in ("512", "4096"):
        result = run("--scan-resilient", sector)
        if "found\t65533\tJPEG" not in result or f"complete\t{len(data)}\t0" not in result:
            raise RuntimeError(result[:500])
    large = run("--scan-large")
    token = large.splitlines()[0].split("\t")[-1]
    if run("--resume", token) != large:
        raise RuntimeError("Replay mismatch")
    if "readable\t65533\tJPEG\t28" not in run("--verify", "JPEG", "65533"):
        raise RuntimeError("Extent mismatch")
    if "assembled\tJPEG\t28" not in run("--fragments", "JPEG", "65533:12,65545:16", "CHECK"):
        raise RuntimeError("Fragment mismatch")
    run("--fragments", "JPEG", "65533:12,65544:16", "CHECK", success=False)
    run("--verify", "JPEG", "65534", success=False)
    run("--resume", "invalid", success=False)

print(json.dumps(dict(commit=os.getenv("GITHUB_SHA"), platform=platform.platform(),
    engine_sha256=hashlib.sha256(engine.read_bytes()).hexdigest(), fixture_sha256=digest,
    synthetic_bytes=len(data), elapsed_seconds=round(time.monotonic()-start, 3),
    passed=["sector512", "sector4096", "checkpoint replay", "JPEG extent", "invalid inputs", "source unchanged"],
    excluded=["physical media", "cross-device export", "real 8 TB endurance"]), indent=2))
