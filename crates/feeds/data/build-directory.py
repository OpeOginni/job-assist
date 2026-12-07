#!/usr/bin/env python3
"""Build boards.tsv (ats, region, board, name) from the career-ops employer registry.

Usage: python3 -I build-directory.py <career-ops>/employers/boards > boards.tsv

The registry is CC BY 4.0 (see ATTRIBUTION.md). Only the six systems this crate reads are kept.
"""
import json
import pathlib
import sys

SYSTEMS = ["greenhouse", "lever", "ashby", "workable", "smartrecruiters", "recruitee"]


def clean(text):
    return " ".join(str(text or "").split())


def main():
    root = pathlib.Path(sys.argv[1])
    rows = {}
    for ats in SYSTEMS:
        for path in sorted((root / ats).glob("*.ndjson")):
            for line in path.read_text(encoding="utf-8").splitlines():
                if not line.strip():
                    continue
                row = json.loads(line)
                board = clean(row.get("board"))
                name = clean(row.get("name")) or board
                if row.get("ats") != ats or not board:
                    continue
                region = clean(row.get("region"))
                rows.setdefault((ats, region, board.lower()), (ats, region, board, name))
    out = sys.stdout
    for ats, region, board, name in sorted(rows.values(), key=lambda r: (r[3].lower(), r[0], r[2])):
        out.write(f"{ats}\t{region}\t{board}\t{name}\n")


if __name__ == "__main__":
    main()
