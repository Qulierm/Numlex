"""Collects the one-line string literals of the Swift test kit."""
import pathlib, re, sys

literal = re.compile(r'"((?:[^"\\\n]|\\.)*)"')
simple = {"n": "\n", "t": "\t", '"': '"', "\\": "\\", "'": "'", "0": "\0", "r": "\r"}

def unescape(s):
    s = re.sub(r'\\u\{([0-9A-Fa-f]+)\}', lambda m: chr(int(m[1], 16)), s)
    return re.sub(r'\\(.)', lambda m: simple.get(m[1], m[0]), s)

seen = {}
for path in sorted(pathlib.Path(sys.argv[1]).glob("*.swift")):
    for m in literal.finditer(path.read_text()):
        if "\\(" in m[1]:
            continue
        for line in unescape(m[1]).split("\n"):
            if line.strip() and len(line) <= 120 and not any(ord(c) < 32 and c != "\t" for c in line):
                seen[line] = None
pathlib.Path(sys.argv[2]).write_text("\n".join(seen) + "\n")
print(len(seen), "lines")
