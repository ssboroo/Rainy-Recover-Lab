"""Fetch pinned archives to an explicitly chosen staging directory.
No extraction or execution. Run on a build machine, never a recovery source.
"""
import argparse
import hashlib
import json
from pathlib import Path
import tempfile
import urllib.request
import os

def fetch(url, expected, target):
    if target.exists():
        raise FileExistsError(target)
    temp = None
    try:
        with tempfile.NamedTemporaryFile(dir=target.parent, delete=False) as out:
            temp = Path(out.name)
            digest = hashlib.sha256()
            total = 0
            with urllib.request.urlopen(url, timeout=30) as response:
                while True:
                    chunk = response.read(65536)
                    if not chunk:
                        break
                    total += len(chunk)
                    if total > 256 * 1024 * 1024:
                        raise ValueError("archive exceeds size limit")
                    digest.update(chunk)
                    out.write(chunk)
            if digest.hexdigest() != expected:
                raise ValueError("SHA256 mismatch")
        os.link(temp, target)
    finally:
        if temp is not None:
            temp.unlink(missing_ok=True)

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("staging", type=Path)
    args = parser.parse_args()
    lock = json.loads(Path(__file__).with_name("siegfried-lock.json").read_text(encoding="utf-8"))
    args.staging.mkdir(parents=True, exist_ok=True)
    base = "https://github.com/richardlehane/siegfried/releases/download/v" + lock["version"]
    for asset in lock["assets"]:
        name = asset["name"]
        if Path(name).name != name or not name.endswith(".zip"):
            raise ValueError("invalid archive name")
        fetch(base + "/" + name, asset["sha256"], args.staging / name)
        print("verified:", name)

if __name__ == "__main__":
    main()
