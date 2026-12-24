"""Stage pinned archives in a new build directory, never on recovery media."""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import shutil
import stat
import tempfile
import zipfile

def stage(archives, destination):
    lock = json.loads(Path(__file__).with_name("siegfried-lock.json").read_text(encoding="utf-8"))
    destination.mkdir(parents=False, exist_ok=False)
    try:
        total = 0
        count = 0
        for asset in lock["assets"]:
            with tempfile.TemporaryFile() as verified:
                digest = hashlib.sha256()
                size = 0
                with (archives / asset["name"]).open("rb") as source:
                    while chunk := source.read(65536):
                        size += len(chunk)
                        if size > 256 * 1024 * 1024:
                            raise ValueError("archive too large")
                        digest.update(chunk)
                        verified.write(chunk)
                if digest.hexdigest() != asset["sha256"]:
                    raise ValueError("SHA256 mismatch")
                verified.seek(0)
                with zipfile.ZipFile(verified) as archive:
                    root = destination / Path(asset["name"]).stem
                    root.mkdir()
                    for entry in archive.infolist():
                        count += 1
                        total += entry.file_size
                        if count > 4096 or total > 512 * 1024 * 1024:
                            raise ValueError("extraction limit exceeded")
                        name = entry.filename
                        parts = name.rstrip("/").split("/")
                        if any(not p or p in (".", "..") or p.endswith((".", " "))
                               or any(ord(c)<32 or c in '\\:<>"|?*' for c in p)
                               or p.split(".")[0].upper() in
                               {"CON","PRN","AUX","NUL",*(f"COM{i}" for i in range(1,10)),*(f"LPT{i}" for i in range(1,10))}
                               for p in parts):
                            raise ValueError("unsafe archive path")
                        mode = stat.S_IFMT(entry.external_attr >> 16)
                        if mode not in (0, stat.S_IFREG, stat.S_IFDIR):
                            raise ValueError("unsupported archive entry")
                        target = root.joinpath(*PurePosixPath(name).parts)
                        if entry.is_dir():
                            target.mkdir(parents=True, exist_ok=True)
                        else:
                            target.parent.mkdir(parents=True, exist_ok=True)
                            with archive.open(entry) as src, target.open("xb") as dst:
                                remaining = entry.file_size
                                while chunk := src.read(65536):
                                    remaining -= len(chunk)
                                    if remaining < 0:
                                        raise ValueError("size mismatch")
                                    dst.write(chunk)
                                if remaining:
                                    raise ValueError("truncated archive")
    except BaseException:
        shutil.rmtree(destination)
        raise

if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("archives", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    stage(args.archives, args.destination)
