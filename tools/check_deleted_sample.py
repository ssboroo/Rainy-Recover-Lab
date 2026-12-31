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

# No offsets, names or original contents are supplied to deep scan. Verify
# its result through the shipping verifier and preview paths, then compare.
ntfs = Path(sys.argv[3]).resolve()
before = hashlib.sha256(ntfs.read_bytes()).digest()
with ntfs.open("rb") as stream:
    bpb = stream.read(512)
    sector, spc = struct.unpack_from("<HB", bpb, 11)
    sectors, mft = struct.unpack_from("<QQ", bpb, 40)
    stream.seek(mft * spc * sector)
    first = stream.read(1024)
    print("Rainy sample - NTFS parameters", bpb[3:11], sector, spc, sectors, mft,
          bpb[64], bpb[510:512].hex(), first[:8].hex(), first[20:32].hex())
    if first.startswith(b"FILE"):
        attr = int.from_bytes(first[20:22], "little")
        while 0 < attr < len(first)-16:
            kind, n = struct.unpack_from("<II", first, attr)
            if n == 0 or kind == 0xffffffff:
                break
            if kind == 128:
                print("Rainy sample - system table mapping", first[attr:attr+min(80, n)].hex())
            attr += n
hits = [line.split("\t") for line in run("--scan-resilient", "512", src=ntfs).splitlines()
        if line.startswith("found\t") and line.endswith("\tPNG")]
assert len(hits) == 1, hits[:3]
offset = hits[0][1]
verified = run("--verify", "PNG", offset, src=ntfs).strip().split("\t")
assert verified == ["readable", offset, "PNG", str(len(original))], verified
view = subprocess.run([engine, "--preview", ntfs, "--offset", offset,
                       "--length", verified[-1], "--json"], timeout=30, capture_output=True, check=True)
assert base64.b64decode(json.loads(view.stdout)["image_base64"], validate=True) == original
print("Rainy sample - NTFS deep scan and exact PNG readback", len(original), "bytes")
geometry = run("--geometry", src=ntfs)
assert "NTFS Some" in geometry, geometry
deleted = run("--deleted", src=ntfs)
record_ids = [row.split("\t")[-1] for row in deleted.splitlines() if "\tБороо.png\t" in row]
print("Rainy sample - NTFS named records after driver deletion", len(record_ids))
if record_ids:
    entry = json.loads(run("--ntfs-recover", record_ids[0], "PREVIEW", src=ntfs))
    assert base64.b64decode(entry["image_base64"], validate=True) == original
assert before == hashlib.sha256(ntfs.read_bytes()).digest()
