#!/usr/bin/env python3
"""Source-only regression guard: integer DATA mail has no control authority.

Not a compiler, actor-runtime, authentication or private-heap proof.
"""
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parent.parent
FILES = [
    ROOT / "src/main.atto",
    ROOT / "src/net/listener.atto",
    ROOT / "src/net/connection.atto",
]
START = re.compile(r"\breceive\s*\(\s*ActorMail<int>\s+mail\s*\)\s*:\s*void\s*\{")

def contains_only_return(body: str) -> bool:
    # Ignore line comments; executable DATA ingress may only return.
    code = "\n".join(line.split("//", 1)[0] for line in body.splitlines())
    return re.sub(r"\s+", "", code) == "return;"

def verify(path: Path) -> None:
    source = path.read_text(encoding="utf-8")
    matches = list(START.finditer(source))
    if len(matches) != 1:
        raise AssertionError(f"{path}: expected exactly one integer DATA ingress")
    # Braces are balanced independently of indentation; every executable
    # statement in the receive block must be the unguarded no-op return.
    pos, depth = matches[0].end(), 1
    start = pos
    while pos < len(source) and depth:
        if source.startswith("//", pos):
            end = source.find("\n", pos)
            pos = len(source) if end < 0 else end
            continue
        if source[pos] == "{":
            depth += 1
        elif source[pos] == "}":
            depth -= 1
        pos += 1
    if depth != 0 or not contains_only_return(source[start:pos-1]):
        raise AssertionError(f"{path}: forbidden executable integer mailbox control")

if __name__ == "__main__":
    for bad in (
        "self.stop_listener(); return;",
        "if mail.value == 3 then self.close_session(); fi return;",
        "self.handle_state(|s| -> { s.closed = true; }); return;",
    ):
        assert not contains_only_return(bad), "negative mutation bypass"
    for path in FILES:
        verify(path)
    print("NATS_INTEGER_DATA_CONTROL=DENIED (source-only gate)")
