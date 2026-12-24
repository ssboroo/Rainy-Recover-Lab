"""Convert exact fixed BOF DROID signatures to Rainy TSV; no network access.
Usage: python tools/import_droid.py DROID_SignatureFile.xml output.tsv
Complex, alternative, variable-offset and container signatures are skipped.
Review upstream license and retain source provenance before distribution.
"""
import argparse
import hashlib
import json
import pathlib
import re
import xml.etree.ElementTree as ET

def local(e):
    return e.tag.rsplit("}", 1)[-1]

def children(e, name):
    return [x for x in e if local(x) == name]

def convert(root):
    signatures = {}
    for sig in root.iter():
        if local(sig) != "InternalSignature":
            continue
        seqs = children(sig, "ByteSequence")
        if len(seqs) != 1:
            continue
        seq = seqs[0]
        if seq.get("Reference") != "BOFoffset":
            continue
        subs = children(seq, "SubSequence")
        if len(subs) != 1:
            continue
        sub = subs[0]
        if sub.get("SubSeqMinOffset", "0") != sub.get("SubSeqMaxOffset", "0"):
            continue
        if any(local(x) != "Sequence" for x in sub):
            continue
        vals = children(sub, "Sequence")
        if len(vals) != 1:
            continue
        h = "".join((vals[0].text or "").split()).upper()
        if not re.fullmatch(r"(?:[0-9A-F]{2}){4,128}", h):
            continue
        try:
            offset = int(sub.get("SubSeqMinOffset", "0"))
        except ValueError:
            continue
        if offset < 0 or offset + len(h)//2 > 65536:
            continue
        signatures[sig.get("ID")] = (offset, h)
    rows = set()
    registered = set()
    for fmt in root.iter():
        if local(fmt) != "FileFormat":
            continue
        puid = fmt.get("PUID", "")
        if not re.fullmatch(r"(?:x-)?fmt/[0-9]+", puid):
            continue
        registered.add(puid)
        for ref in children(fmt, "InternalSignatureID"):
            if (ref.text or "").strip() in signatures:
                offset, h = signatures[ref.text.strip()]
                rows.add((puid, offset, h))
    return sorted(rows), registered

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("source", type=pathlib.Path)
    p.add_argument("output", type=pathlib.Path)
    args = p.parse_args()
    with args.source.open("rb") as f:
        raw = f.read(64*1024*1024+1)
    if len(raw)>64*1024*1024 or b"<!DOCTYPE" in raw.upper() or b"<!ENTITY" in raw.upper() or b"\x00" in raw:
        raise ValueError("unsupported XML input")
    rows, registered = convert(ET.fromstring(raw))
    result = "".join(f"{i}\t{o}\t{h}\n" for i,o,h in rows)
    if len(rows)>32768 or len(result)>4*1024*1024:
        raise ValueError("catalog exceeds runtime limits")
    with args.output.open("x", encoding="ascii") as f:
        f.write(result)
    print(json.dumps({"source_sha256":hashlib.sha256(raw).hexdigest(),"registered_formats":len(registered),"imported_formats":len({r[0] for r in rows}),"rules":len(rows)}))
if __name__ == "__main__":
    main()
