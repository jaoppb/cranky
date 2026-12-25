#!/usr/bin/env python3
"""Print the tokens of assets/styles/base.css as the JSON `sync_tokens.js` takes.

Usage: python3 -I tokens.py <path to base.css>

A token is a custom property of the first `* { }` block. A value this script
cannot type is an error, so a new kind of token is never skipped silently.
"""

import json
import re
import sys


def parse(value):
    if re.fullmatch(r"#[0-9a-fA-F]{6}", value):
        return {"type": "COLOR", "value": value.lower()}
    if match := re.fullmatch(r"(-?\d+(?:\.\d+)?)px", value):
        return {"type": "FLOAT", "value": float(match[1])}
    if match := re.fullmatch(r'"([^"]+)"', value):
        return {"type": "STRING", "value": match[1]}
    gradient = r"linear-gradient\((-?\d+)deg,\s*var\((--[\w-]+)\),\s*var\((--[\w-]+)\)\)"
    if match := re.fullmatch(gradient, value):
        return {"type": "GRADIENT", "angle": int(match[1]), "stops": [match[2], match[3]]}
    raise SystemExit(f"tokens.py: cannot type the value {value!r}")


def tokens(sheet):
    sheet = re.sub(r"/\*.*?\*/", "", sheet, flags=re.S)
    block = re.search(r"(?:^|\})\s*\*\s*\{([^}]*)\}", sheet)
    if not block:
        raise SystemExit("tokens.py: no `* { }` block")
    declared = re.findall(r"(--[\w-]+)\s*:\s*([^;]+);", block[1])
    return {name: parse(value.strip()) for name, value in declared}


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    with open(sys.argv[1], encoding="utf-8") as file:
        print(json.dumps(tokens(file.read()), separators=(",", ":")))
