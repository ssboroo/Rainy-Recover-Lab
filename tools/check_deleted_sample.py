"""Cross-check deleted-file results against the original PNG bytes, without mounting an image."""
import base64
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

engine, image = map(lambda p: Path(p).resolve(), sys.argv[1:3])
icon = Path("desktop/Assets/RainDisk.ico").read_bytes()
count, = struct.unpack_from("<H", icon, 4)
length, pos = struct.unpack_from("<II", icon, 6 + (count - 1) * 16 + 8)
original = icon[pos:pos + length]
source = image.read_bytes()


def run(*args, src=image, ok=True):
    result = subprocess.run([engine, *args, src], capture_output=True, timeout=30)
    if (result.returncode == 0) != ok or not 0 <= result.returncode <= 99:
        raise RuntimeError((args, result.returncode, result.stderr[:300]))
    return result.stdout.decode("utf-8")


rows = [line.split("\t") for line in run("--fat32-deleted").splitlines() if line.startswith("PNG\t")]
assert len(rows) == 1, rows[:2]
_, folder, name, size, entry, cluster = rows[0]
assert folder == "/PHOTOS/" and name.endswith("AINY.PNG") and int(size) == len(original), rows[0]
assert "assembled\tPNG\t" + size in run("--fat-chain", entry, "CHECK")
preview = json.loads(run("--fat-chain", entry, "PREVIEW"))
assert base64.b64decode(preview["image_base64"], validate=True) == original
assert source == image.read_bytes()
print("Rainy sample recovery - exact PNG readback", len(original), hashlib.sha256(original).hexdigest())
with tempfile.TemporaryDirectory() as folder:
    damaged = Path(folder) / "bad.img"
    b = bytearray(source)
    start = source.index(original)
    b[start + len(original)//2] ^= 1
    damaged.write_bytes(b)
    run("--fat-chain", entry, "CHECK", src=damaged, ok=False)
    # An allocated neighbour must never be inferred as a continuation.
    b = bytearray(source)
    for table in (32, 632):
        struct.pack_into("<I", b, table*512 + 4*(int(cluster)+1), 0x0fffffff)
    damaged.write_bytes(b)
    run("--fat-chain", entry, "CHECK", src=damaged, ok=False)
    print("Rainy sample - rejected a CRC error and a reallocated cluster")
