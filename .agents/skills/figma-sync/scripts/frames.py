#!/usr/bin/env python3
"""Print the manifest of reference images `sync_frames.js` takes, one per image.

Usage: python3 -I frames.py <target/gallery/images>

Each entry is `module/case WIDTHxHEIGHT sha1-prefix`, joined by `;`. The `@2x`
images are left out: they duplicate the composed bar.
"""

import hashlib
import pathlib
import struct
import sys


def entry(root, path):
    data = path.read_bytes()
    width, height = struct.unpack(">II", data[16:24])
    identity = path.relative_to(root).with_suffix("").as_posix()
    return f"{identity} {width}x{height} {hashlib.sha1(data).hexdigest()[:10]}"


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    root = pathlib.Path(sys.argv[1])
    images = sorted(p for p in root.rglob("*.png") if "@2x" not in p.name)
    if not images:
        raise SystemExit(f"frames.py: no images under {root}; run `just gallery`")
    print(";".join(entry(root, path) for path in images))
