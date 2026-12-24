"""Convert fixed BOF/EOF DROID signatures with byte wildcards to Rainy TSV; no network access.
Usage: python tools/import_droid.py DROID_SignatureFile.xml output.tsv
Complex and container signatures are skipped; bounded offset ranges are supported.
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
        rules = []
        for seq in seqs:
            if seq.get("Reference") not in ("BOFoffset", "EOFoffset"):
                break
            subs = children(seq, "SubSequence")
            if len(subs) > 1:
                if seq.get("Reference") != "BOFoffset" or len(subs) > 32:
                    break
                anchors = []
                bounds = []
                for index, part in enumerate(subs, 1):
                    vals = children(part, "Sequence")
                    if (part.get("Position") != str(index) or part.get("MinFragLength") != "0"
                        or any(local(x) not in ("Sequence", "DefaultShift", "Shift") for x in part)
                        or len(vals) != 1):
                        break
                    h = "".join((vals[0].text or "").split()).upper()
                    if not re.fullmatch(r"(?:[0-9A-F]{2}){1,128}", h):
                        break
                    try:
                        lo = int(part.attrib["SubSeqMinOffset"])
                        hi = int(part.attrib["SubSeqMaxOffset"])
                    except (KeyError, ValueError):
                        break
                    if not 0 <= lo <= hi <= 4096 or (index == 1 and hi-lo > 256):
                        break
                    anchors.append(h)
                    bounds.append((lo, hi))
                if len(anchors) != len(subs) or sum(len(h) for h in anchors) < 8:
                    break
                lo, hi = bounds[0]
                position = str(lo) if lo == hi else f"{lo}..{hi}"
                expression = anchors[0] + "".join(f"{{{a},{b}}}{h}" for (a,b),h in zip(bounds[1:],anchors[1:]))
                rules.append((position, expression))
                continue
            if len(subs) != 1:
                break
            sub = subs[0]
            if any(local(x) not in ("Sequence", "DefaultShift", "Shift") for x in sub):
                break
            vals = children(sub, "Sequence")
            if len(vals) != 1:
                break
            h = "".join((vals[0].text or "").split()).upper()
            tokens = re.findall(r"\[[0-9A-F]{2}:[0-9A-F]{2}\]|[0-9A-F?]{2}", h)
            if "".join(tokens) != h or not 4 <= len(tokens) <= 128:
                break
            fixed = 0
            valid = True
            for token in tokens:
                if token.startswith("["):
                    lo, hi = int(token[1:3], 16), int(token[4:6], 16)
                    if lo > hi:
                        valid = False
                        break
                    fixed += 8 if lo == hi else 0
                else:
                    fixed += 4 * sum(ch != "?" for ch in token)
            if not valid or fixed < 32:
                break
            try:
                offset = int(sub.get("SubSeqMinOffset", "0"))
                maximum = int(sub.get("SubSeqMaxOffset", "0"))
            except ValueError:
                break
            if offset < 0 or maximum < offset or maximum-offset > 256 or maximum + len(tokens) > 65536:
                break
            position = str(offset) if offset == maximum else f"{offset}..{maximum}"
            if seq.get("Reference") == "EOFoffset":
                position = "EOF:" + position
            rules.append((position, h))
        if rules and len(rules) == len(seqs):
            signatures[sig.get("ID")] = rules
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
                for offset, h in signatures[ref.text.strip()]:
                    rows.add((puid + "@" + ref.text.strip(), offset, h))
    return sorted(rows), registered

def self_test():
    root = ET.fromstring('<root><InternalSignature ID="1"><ByteSequence Reference="EOFoffset"><SubSequence SubSeqMinOffset="2" SubSeqMaxOffset="2"><Sequence>4142??4344</Sequence></SubSequence></ByteSequence></InternalSignature><FileFormat PUID="fmt/1"><InternalSignatureID>1</InternalSignatureID></FileFormat></root>')
    assert convert(root) == ([("fmt/1@1", "EOF:2", "4142??4344")], {"fmt/1"})

def main():
    self_test()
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
    print(json.dumps({"source_sha256":hashlib.sha256(raw).hexdigest(),"registered_formats":len(registered),"imported_formats":len({r[0].split("@")[0] for r in rows}),"rules":len(rows)}))
if __name__ == "__main__":
    main()
