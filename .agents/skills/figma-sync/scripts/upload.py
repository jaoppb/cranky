#!/usr/bin/env python3
"""POST gallery images to the single-use URLs of `upload_assets`, in order.

Usage: python3 -I upload.py <target/gallery/images> <list> <first> <id>...

<list> holds one `module/case` per line, in the order of the node ids given to
`upload_assets`; <first> is the line (from 0) the first URL belongs to; each
<id> is the part of a `submitUrl` between `/upload/` and `/submit`.
"""

import concurrent.futures
import pathlib
import sys
import urllib.request

URL = "https://mcp.figma.com/mcp/upload/{}/submit?scaleMode=FILL"


def post(job):
    path, upload = job
    request = urllib.request.Request(
        URL.format(upload), data=path.read_bytes(), headers={"Content-Type": "image/png"}
    )
    try:
        with urllib.request.urlopen(request, timeout=60) as response:
            response.read()
    except OSError as error:
        return f"{path}: {error}"
    return None


if __name__ == "__main__":
    if len(sys.argv) < 5:
        raise SystemExit(__doc__)
    root, names = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]).read_text().split()
    ids = sys.argv[4:]
    batch = names[int(sys.argv[3]) :][: len(ids)]
    if len(batch) != len(ids):
        raise SystemExit(f"upload.py: {len(ids)} URLs for {len(batch)} images")
    jobs = [(root / f"{name}.png", upload) for name, upload in zip(batch, ids)]
    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
        failed = [error for error in pool.map(post, jobs) if error]
    print(f"uploaded {len(jobs) - len(failed)} of {len(jobs)}")
    if failed:
        raise SystemExit("\n".join(failed))
