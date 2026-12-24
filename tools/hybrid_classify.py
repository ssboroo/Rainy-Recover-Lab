"""Reconcile captured hybrid CLI output; never modify the identified file."""
import argparse
import json
import re
from pathlib import Path

PUID = re.compile(r"(?:fmt|x-fmt)/[0-9]+", re.ASCII)

def classify(native, external):
    a = {line.split("\t", 1)[1] for line in native.splitlines()
         if line.startswith("native-candidate\t") and PUID.fullmatch(line.split("\t", 1)[1])}
    files = external.get("files", [])
    if len(files) != 1 or files[0].get("errors"):
        raise ValueError("expected one successfully inspected file")
    b = {m["id"] for m in files[0].get("matches", [])
         if m.get("ns") == "pronom" and PUID.fullmatch(m.get("id", ""))}
    common = a & b
    if len(a | b) == 1:
        status = "agreement" if common else "single-engine"
    elif not a and not b:
        status = "unknown"
    else:
        status = "ambiguous"
    return {"status": status, "native": sorted(a), "external": sorted(b),
            "agreement": sorted(common), "candidates": sorted(a | b)}

# Conservative MIME allowlist: suggestions only, never rename or repair.
ROUTES = {
    "image/jpeg": ("jpg", "jpeg"),
    "image/png": ("png", "png"),
    "application/zip": ("zip", "zip"),
    "application/pdf": ("pdf", "pdf"),
    "video/mp4": ("mp4", "video"),
    "video/quicktime": ("mov", "video"),
    "application/vnd.sqlite3": ("sqlite", "sqlite"),
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document": ("docx", "office"),
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet": ("xlsx", "office"),
    "application/vnd.openxmlformats-officedocument.presentationml.presentation": ("pptx", "office"),
}

def suggest_route(result, external):
    fallback = {"extension": "bin", "diagnostic": None, "mime": None}
    if result["status"] != "agreement" or len(result["agreement"]) != 1:
        return fallback
    puid = result["agreement"][0]
    mimes = {m.get("mime") for m in external["files"][0].get("matches", [])
             if m.get("ns") == "pronom" and m.get("id") == puid}
    if len(mimes) != 1:
        return fallback
    mime = next(iter(mimes))
    if not isinstance(mime, str) or mime not in ROUTES:
        return fallback
    extension, diagnostic = ROUTES[mime]
    return {"extension": extension, "diagnostic": diagnostic, "mime": mime}

def read_bounded(path):
    with path.open("rb") as f:
        data = f.read(4*1024*1024+1)
    if len(data)>4*1024*1024:
        raise ValueError("evidence exceeds limit")
    return data.decode("utf-8-sig")

if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("native", type=Path)
    p.add_argument("external", type=Path)
    args = p.parse_args()
    external = json.loads(read_bounded(args.external))
    result = classify(read_bounded(args.native), external)
    result["suggestion"] = suggest_route(result, external)
    print(json.dumps(result, indent=2))
