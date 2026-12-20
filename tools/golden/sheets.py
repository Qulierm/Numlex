"""Makes sheets for golden recordings: totals, subtotals, tags and references."""
import random
import sys

random.seed(int(sys.argv[1]) if len(sys.argv) > 1 else 7)
STRESS = len(sys.argv) > 2 and sys.argv[2] == "stress"
pick = random.choice
MARK = "\ufffc"

def enc(s):
    return (s.replace("\\", "\\\\").replace("\n", "\\n")
             .replace("\t", "\\t").replace("\r", "\\r"))

def utf16(s):
    return len(s.encode("utf-16-le")) // 2

class Builder:
    def __init__(self):
        self.lines = []
        self.placements = []  # (source index or -1, label, literal line index, utf16 offset)

    def add(self, line):
        self.lines.append(line)
        return len(self.lines) - 1

    def token_line(self, text, refs=()):
        """`{}` placeholders in text become markers; refs are (source,label)."""
        line = ""
        markers = []
        refs = list(refs)
        n = 0
        for ch in text:
            if ch == "\u00a4":
                line += MARK
                markers.append(utf16(line) - 1)
                n += 1
            else:
                line += ch
        idx = self.add(line)
        for k, pos in enumerate(markers):
            if k < len(refs):
                src, label = refs[k]
                self.placements.append((src, label, idx, pos, True))
            else:
                self.placements.append((-1, 1, idx, pos, False))
        return idx

    def finish(self):
        offsets = []
        acc = 0
        for line in self.lines:
            offsets.append(acc)
            acc += utf16(line) + 1
        refs = []
        for src, label, line, pos, present in self.placements:
            if present:
                refs.append((src, label, offsets[line] + pos))
        refs.sort(key=lambda r: r[2])
        return "\n".join(self.lines), ";".join(f"{s},{l},{p}" for s, l, p in refs)

def emit(name, mode, fmt, profile, content, refs=""):
    print("\t".join([name, mode, fmt, profile, enc(content), refs]))

# ---------------------------------------------------------------- sources
SOURCES = [
    ("plain", "5"),
    ("plain2", "12.5"),
    ("percent", "20%"),
    ("fraction", "1/3"),
    ("multiplier", "1.5x"),
    ("money", "$10"),
    ("rent", "rent = $1200"),
    ("length", "5 km"),
    ("weight", "300 m"),
    ("duration", "1 h 30 min"),
    ("duration2", "2h30m"),
    ("hex", "0xFF"),
    ("mask", "mask = 0xFF"),
    ("bool", "flag = 2 > 1"),
    ("bool2", "true"),
    ("date", "May 5"),
    ("var", "a = 3"),
    ("zero", "0"),
    ("cool", "20 celsius"),
    ("speed", "60 km/h"),
    ("mass", "5 kg"),
    ("cash", "10 USD"),
    ("twohours", "2 h"),
    ("ratio2", "25%"),
    ("neg", "-4"),
    ("third", "1/7"),
    ("big", "1e3"),
    ("dynamic", "rand(1, 6)"),
]
SRC_NUMBERS = {name: i for i, (name, _) in enumerate(SOURCES)}

# ---------------------------------------------------------------- targeted eval sheets
SHEETS = {
    "empty-lines": "",
    "one-blank": "\n",
    "three-blanks": "\n\n",
    "arith": "1 + 2\nx = 5\nx * 3",
    "totals": "10\n20\ntotal\n30\nsubtotal\n40\nsubtotal\ngrand total",
    "named-subtotals": "10\n20\nfirst = subtotal\n5\nsecond = subtotal + 10%\ngrand total\nthird = grand total",
    "sub-total-mix": "1\nsubtotal\n2\n3\nsubtotal - 50%\ngrand total\ntotal\ntotal last 3",
    "tags-basic": "1 #a\n2 #a #b\ntotal of #a\ncount of #b\naverage of #a\n5 #a\nmedian of #a\ntotal of #missing\ncount of #missing\naverage of #missing",
    "tags-segments": "1 #a\n---\n2 #a\ntotal of #a\n3 #a\ntotal of #a",
    "tags-heading": "1 #a\n# H\n2 #a\n3 #a\ntotal of #a\ntotal #a\n4 #a #b\ncount of #b",
    "structural": "# Title\n12,5 + 2\n// note\n// Head\n---\n#food\n   \n1 * 2\n# no-heading\n  # indented",
    "heading-total": "1\n# H\n2\nsubtotal\n3\n---\n4\nsubtotal\ngrand total",
    "tag-forms": "1 #Food\n2 #food #FOOD\ncount of #FOOD\ntotal of #food\n3 #caf\u00e9\ncount of #cafe\u0301\ntotal of #cafe\u0301",
    "tag-invalid": "1 #1bad\n2 #good!\n3 #bad-tag\n4 #ok\ncount of #ok\ntotal of #ok",
    "tag-only": "#tag\n#tag\n1 #tag\ncount of #tag",
    "constants": "1\n2\ntotal\nsubtotal\ngrand total\nx = 5\ntotal = 8\nsubtotal = 9",
    "last-window": "1\n2\n3\ntotal last 2\ntotal last 2\n4\n5\ntotal last 1",
    "last-ineligible": "10\n20\n\nplain prose\n$5\ntotal last 4\nx = 5\nx + 1\n3 kg\ntotal last 4",
    "last-grammar": "1\n2\ntotal last 007\n1\n2\ntotal last 0\n1\n2\ntotal last -1\n1\n2\ntotal last +1\n1\n2\ntotal last 1.5\n1\n2\ntotal last 1e3\n1\n2\ntotal last\n1\n2\ntotal last 2 extra\n1\n2\ntotal last \u0663",
    "last-errors": "1\n2\n10 ^ 308\n10 ^ 308\ntotal last 2\ntotal",
    "overflow-section": "10 ^ 308\n10 ^ 308\n1\n2\ntotal\n5\n6\ntotal",
    "overflow-last": "10 ^ 308\n10 ^ 308\n1\n2\ntotal last 2\n7\ntotal",
    "mixed-eligible": "x = 5\nx + 5\n$7\n3 kg\ntrue\n50%\n1/4\n0xFF\n2 + 3\ntotal last 9",
    "derived-slots": "10\nsubtotal\n20\nsubtotal\ngrand total\ntotal last 3\ntotal\n10\n20\n# h\ntotal last 5\n10\n20\n---\ntotal last 5\n10\n20\n----\ntotal last 2",
    "subtotal-forms": "5\nsubtotal + 10%\n5\nsubtotal - 10%\n5\nsubtotal + 20 %\n5\nsubtotal+10%\n5\nsubtotal + 10\n5\nsubtotal + 1,5%\n5\nsubtotal + 1000%\n5\nsubtotal + 1001%\n5\nsubtotal + abc%\ngrand total",
    "grand-too-few": "1\nsubtotal\ngrand total\n5\ngrand total\nx = grand total",
    "named-errors": "5\nx = subtotal\ny = subtotal + 10%\nz = grand total\ngrand total\nw = grand total",
    "named-subtotal-const": "5\nsubtotal = subtotal + 10%\n10\nsubtotal\ngrand total",
    "dynamic": "5\nrand(1, 6)\ntotal\n7\nrand(1, 6)\ntotal last 1\n8\ntotal\ntotal last 2",
    "dynamic-named": "rand(1, 6)\nx = rand(1, 6)\nx + 1\ntotal\nfoo = x\nfoo + 2",
    "comment-affects-slots": "1\n// c\n2\n//\ntotal last 3\n1\n// title\n2\ntotal last 2",
    "prose": "hello world\n1 +\nfoo bar = 2\n\"quoted\"\n1 2 3\ntotal",
    "dates": "May 5\nMay 5 + 2 weeks\ntoday + 1 day\nMay 5 + 2 days\ntotal\n10\ntotal",
    "divider-long": "1\n----\n2\ntotal\n1\n---\n2\ntotal",
    "spaces": "   \n\t\n 5 \n\t \ntotal last 2\n  total  \n\tTOTAL\tlast\t1",
    "west": "# h\n1.234,5\n2,5\ntotal",
    "east": "1 234,5\n2 345,5\ntotal",
}
for name, content in SHEETS.items():
    fmt = "west" if name == "west" else "east" if name == "east" else "legacy"
    emit(name, "eval", fmt, "empty", content)
    if name in ("totals", "tags-basic", "subtotal-forms"):
        emit(name + "-const", "eval", fmt, "constants", content)

# ---------------------------------------------------------------- targeted reference sheets
def source_sheet(src_names, name, templates, fmt="legacy", profile="empty"):
    """A prelude of source lines, then one token line per template."""
    b = Builder()
    for s in src_names:
        b.add(SOURCES[SRC_NUMBERS[s]][1])
    for k, template in enumerate(templates):
        # A template names sources with {i} -> index into src_names; bare ¤ uses 0.
        actual = []
        for ch in template:
            if ch == "\u00a4":
                actual.append(0)
        pieces = []
        # Substitution: token `¤n` is replaced by marker referencing src_names[n].
        i = 0
        refs = []
        while i < len(template):
            ch = template[i]
            if ch == "\u00a4":
                if i + 1 < len(template) and template[i + 1].isdigit():
                    n = int(template[i + 1])
                    i += 2
                else:
                    n = 0
                    i += 1
                pieces.append("\u00a4")
                refs.append((SRC_NUMBERS[src_names[n]], n + 1))
            else:
                pieces.append(ch)
                i += 1
        b.token_line("".join(pieces), refs)
    content, refs = b.finish()
    emit(name, "resolve", fmt, profile, content, refs)

SINGLE_SOURCES = ["plain", "plain2", "percent", "fraction", "multiplier", "money", "rent",
                  "length", "weight", "duration", "hex", "mask", "bool", "bool2", "date", "var", "zero", "cool", "speed"]
TEMPLATES = [
    "\u00a4", "\u00a4 + 2", "2 + \u00a4", "\u00a4 - 1", "2 - \u00a4", "\u00a4 * 3", "3 * \u00a4",
    "\u00a4 / 2", "\u00a4 + \u00a4", "\u00a4 * \u00a4", "(\u00a4 + 1) * 2", "-\u00a4", "+\u00a4",
    "\u00a4 ^ 2", "sqrt(\u00a4)", "round(\u00a4 / 3, 2)", "sum(\u00a4, 1, 2)", "abs(\u00a4)",
    "\u00a4 to m", "\u00a4 in EUR", "\u00a4 km to miles", "\u00a4 mg to kg", "\u00a4 in cm",
    "\u00a4 \u00b0C to \u00b0F", "\u00a4 to cm", "\u00a4 in USD", "\u00a4 usd", "\u00a4 eur",
    "x = \u00a4", "y = \u00a4 + 2", "z = sqrt(\u00a4)", "w = \u00a4 ^ 2", "total = \u00a4",
    "\u00a4 of 200", "20% of \u00a4", "200 + \u00a4", "\u00a4 as fraction", "\u00a4 as %",
    "\u00a4 is what % of 200", "\u00a4 to 200 as %", "\u00a4 as x of 200",
    "\u00a4 > 2", "not \u00a4", "if flag then \u00a4 else 2", "\u00a4 and true",
    "\u00a4 & 1", "\u00a4 | 1", "\u00a4 << 1", "0xFF & \u00a4", "\u00a4 in hex", "hex(\u00a4)",
    "\u00a4 xor 3", "\u00a4 and 5",
    "today + \u00a4 days", "May 5 + \u00a4 days", "\u00a4 days ago",
    "lunch was \u00a4 + $5", "\u00a4 + 5 USD", "\u00a4 tip", "average of \u00a4 and 5",
    "half of \u00a4", "\u00a4 squared", "double \u00a4",
    "\u00a4 #tag", "\u00a4 + 1 #tag", "\u00a4 = 2", "a \u00a4", "\u00a4 a", " \u00a4 ",
    "total last \u00a4", "subtotal + \u00a4%", "\u00a4 total", "grand \u00a4",
]
for s in SINGLE_SOURCES:
    source_sheet([s], "ref-single-" + s, TEMPLATES)

PAIRS = [("plain", "plain"), ("plain", "money"), ("length", "length"), ("length", "weight"),
         ("duration", "duration"), ("hex", "hex"), ("plain", "percent"), ("fraction", "plain"),
         ("percent", "percent"), ("bool", "bool"), ("plain", "bool"), ("money", "rent"),
         ("date", "plain"), ("var", "plain"), ("speed", "length"), ("zero", "plain")]
PAIR_TEMPLATES = [
    "\u00a40 + \u00a41", "\u00a40 - \u00a41", "\u00a40 * \u00a41", "\u00a40 / \u00a41",
    "(\u00a40 + \u00a41) * 2", "\u00a40 > \u00a41", "if \u00a40 > \u00a41 then \u00a40 else \u00a41",
    "\u00a40 and \u00a41", "\u00a40 & \u00a41", "\u00a40 in EUR", "\u00a40 km + \u00a41",
    "average of \u00a40 and \u00a41", "sum of \u00a40 and \u00a41", "x = \u00a40 + \u00a41",
    "\u00a40 + \u00a41 #a #b", "total last \u00a40",
]
for a, b in PAIRS:
    source_sheet([a, b], f"ref-pair-{a}-{b}", PAIR_TEMPLATES)

# one sheet with all kinds and a run of expressions
source_sheet(SINGLE_SOURCES[:12], "ref-all-kinds", [
    "\u00a40 + \u00a41", "\u00a40 * \u00a42", "\u00a45 + \u00a44", "\u00a46 to m", "\u00a48 in EUR",
    "\u00a49 > 1", "\u00a410 & 1", "\u00a48 and \u00a49", "average of \u00a40 and \u00a41",
    "\u00a48 in cm", "\u00a45 + 5 USD",
])
# source sheets under every format / profile
for fmt in ("legacy", "west", "east"):
    source_sheet(["plain", "money", "length", "duration", "hex"], f"ref-format-{fmt}",
                 ["\u00a40 + 2", "\u00a41 + 5", "\u00a42 to m", "\u00a43 + 30 min", "\u00a44 & 1", "\u00a41"],
                 fmt=fmt)
for profile in ("constants", "metric", "us", "uk"):
    source_sheet(["plain", "money", "length", "hex"], f"ref-profile-{profile}",
                 ["\u00a40 + 2", "\u00a41 + 5", "\u00a42 + 5 km", "\u00a42", "\u00a40", "total"],
                 profile=profile)

# eval of a source sheet with tags/totals for aggregate observation of token lines
def ref_totals(name, content_builder, refs, fmt="legacy"):
    content, encoded = content_builder.finish()
    emit(name, "resolve", fmt, "empty", content, encoded)

for label, extra in [
    ("ref-totals", ["\u00a40 + 1", "total", "10", "\u00a40 * 2", "subtotal", "grand total"]),
    ("ref-tags", ["\u00a40 + 1 #a", "5 #a", "total of #a", "\u00a40 #b", "count of #b"]),
    ("ref-derived", ["10", "total", "\u00a40", "subtotal", "\u00a40", "grand total", "\u00a40"]),
]:
    b = Builder()
    src = b.add("5")
    for line in extra:
        refs = []
        if "\u00a4" in line:
            refs = [(src, 1 + extra.index(line))]
        # replace tokens via token_line
        b.token_line(line.replace("\u00a40", "\u00a4"), refs)
    content, refs = b.finish()
    emit(label, "resolve", "legacy", "empty", content, refs)

# ---------------------------------------------------------------- broken / forward / orphan / unicode offsets
for mode in ("resolve",):
    b = Builder()
    b.add("5")
    b.add("10")
    # forward reference to line 2 (below)
    b.token_line("\u00a4 + 1", [(2, 3)])
    # missing source id (-1)
    b.token_line("\u00a4 + 2", [(-1, 9)])
    # valid reference plus forward in one line
    b.token_line("\u00a4 + \u00a4", [(0, 1), (4, 5)])
    # orphan marker with no sidecar
    b.token_line("\u00a4")
    # markers after non-BMP text and Cyrillic
    b.token_line("\U0001f600 + \u00a4", [(0, 4)])
    b.token_line("\u0446\u0435\u043d\u0430 + \u00a4", [(1, 5)])
    # two references to the same line
    b.token_line("\u00a4 + \u00a4", [(0, 1), (0, 2)])
    content, refs = b.finish()
    emit("ref-broken", mode, "legacy", "empty", content, refs)

b = Builder()
b.add("5")
# marker has no sidecar; bare token -> broken line 1
b.token_line("\u00a4")
b.add("7")
# a line with marker and literal prefix that hides it from conversions
b.token_line("x \u00a4", [(0, 1)])
b.token_line("1 \u00a4", [(0, 1)])
b.token_line("(\u00a4)", [(0, 1)])
content, refs = b.finish()
emit("ref-orphans", "resolve", "legacy", "empty", content, refs)

b = Builder()
b.add("5")
b.add("6")
# duplicate sidecars at the same location: the last one wins
b.lines.append(MARK)
pos = utf16(b.lines[-1]) - 1
b.placements.append((0, 1, 2, pos, True))
b.placements.append((1, 2, 2, pos, True))
content, refs = b.finish()
emit("ref-duplicate-sidecar", "resolve", "legacy", "empty", content, refs)

# dynamic source token is broken, dynamic total token is broken
b = Builder()
b.add("rand(1, 6)")
b.token_line("\u00a4 + 1", [(0, 1)])
b.add("5")
b.add("subtotal")
b.add("rand(1, 6)")
b.add("total")
b.token_line("\u00a4", [(5, 6)])
b.token_line("\u00a4", [(4, 5)])
content, refs = b.finish()
emit("ref-dynamic", "resolve", "legacy", "empty", content, refs)

# ---------------------------------------------------------------- random eval sheets
NUMS = ["0", "1", "2", "3", "5", "7.5", "0.1", "1,234.5", "1.234,5", "1 234", "-4", "12", "100",
        "1e3", "5k", "2M", "1/3", "0xFF", "3 thousand", "50%", "10%"]
MONEY = ["$5", "$1,200", "\u20ac30", "40 EUR", "5 usd", "\u00a32.50", "$3k", "CHF 5", "100 \u20bd",
         "$-4", "$.5", "12 rub"]
UNITS = ["km", "m", "cm", "ft", "kg", "g", "lb", "L", "ml", "h", "min", "s", "days", "weeks",
         "km/h", "m/s", "m\u00b2", "m^2", "kg/m\u00b3", "MB", "GB", "C", "\u00b0F", "px", "inches",
         "kWh", "W", "N", "Pa", "hours", "minutes", "USD/h", "mm"]
DURATIONS = ["1 h 30 min", "2h30m", "1h", "90 min", "1 day 2 h", "5m 3s", "1h30", "3 weeks 2 days",
             "1.5h 10 min", "10 s 5 ms"]
PERCENTS = ["5%", "20 %", "12.5%", "0%", "-10%", "250%", "15 percent", "2x"]
WORDS = ["lunch", "was", "tip", "people", "apples", "for", "the", "of", "per", "at", "each",
         "bought", "and", "or", "not", "pi", "sqrt"]

def atom():
    p = random.random()
    if p < 0.30:
        return pick(NUMS)
    if p < 0.42:
        return pick(MONEY)
    if p < 0.58:
        return pick(NUMS) + pick([" ", " ", " "]) + pick(UNITS)
    if p < 0.68:
        return pick(DURATIONS)
    if p < 0.78:
        return pick(PERCENTS)
    if p < 0.86:
        return "x"
    if p < 0.92:
        return "total"
    return pick(["flag", "a", "$5"])

def expr():
    left = atom()
    for _ in range(random.randint(0, 2)):
        op = pick(["+", "-", "*", "/", " + ", " - ", " * ", " / ", " \u00d7 ", " \u00f7 ", " and ", " or ", " & ", " | "])
        left += op + atom()
    if random.random() < 0.2:
        left = "(" + left + ")"
    return left

def sheet_line():
    p = random.random()
    if p < 0.10:
        return pick(["", "   ", "// quiet", "// A title", "# Heading", "---", "----", "#tag", "  #tag"])
    if p < 0.19:
        return pick(["total", "TOTAL", " total ", "total last 1", "total last 2", "total last 3",
                     "total last 0", "total last 99", "subtotal", "subtotal + 10%", "subtotal - 5%",
                     "grand total", "x = subtotal", "y = subtotal + 10%", "z = grand total",
                     "total of #a", "count of #a", "average of #a", "median of #a"])
    if p < 0.27:
        return pick(["x = ", "total = ", "price = ", "my value = ", "a b = "]) + expr()
    if p < 0.32:
        return pick(["5 #a", "7 #a #b", "3 #b", "10 #a", "1.5 #a", "x #a", "true #a", "$5 #a", "5 km #a"])
    if p < 0.38:
        return pick(["rand(1, 6)", "rand(1, 6) + 1", "x = rand(1, 6)", "total", "total last 2", "5"])
    if p < 0.44:
        return pick(["May 5", "today + 1 day", "May 5 + 2 weeks", "christmas 2026", "easter 2027", "May 5"])
    if p < 0.50:
        return pick(["\u00a4", "\u00a4 + 1"])  # markers in eval mode have no sidecar
    return expr() + pick([" #a", " #b", " #a #b", ""])

for i in range(3000 if STRESS else 220):
    n = random.randint(1, 14)
    fmt = pick(["legacy", "west", "east"])
    profile = pick(["empty", "empty", "empty", "constants", "metric", "us", "uk"])
    content = "\n".join(sheet_line() for _ in range(n))
    emit(f"random-eval-{i}", "eval", fmt, profile, content)

# ---------------------------------------------------------------- random reference sheets
REF_TOKENS = ["\u00a4", "\u00a40", "\u00a41", "\u00a42"]
REF_TEMPLATES = [
    "\u00a4", "\u00a4 + 2", "2 + \u00a4", "\u00a4 - 1", "\u00a4 * 3", "\u00a4 / 2", "-\u00a4",
    "(\u00a4 + 1) * 2", "\u00a4 ^ 2", "sqrt(\u00a4)", "round(\u00a4, 1)", "abs(\u00a4)",
    "\u00a4 to m", "\u00a4 in EUR", "\u00a4 to km", "\u00a4 in cm", "\u00a4 km to miles", "\u00a4 mg to kg",
    "x = \u00a4", "y = \u00a4 + 2", "z = sqrt(\u00a4)", "total = \u00a4", "a b = \u00a4 * 2",
    "\u00a4 of 200", "20% of \u00a4", "200 + \u00a4", "\u00a4 as fraction", "\u00a4 as %",
    "\u00a4 is what % of 200", "\u00a4 as x of 200",
    "\u00a4 > 2", "not \u00a4", "if flag then \u00a4 else 2", "\u00a4 and true", "\u00a4 and 5",
    "\u00a4 & 1", "\u00a4 | 1", "\u00a4 << 1", "0xFF & \u00a4", "\u00a4 in hex", "hex(\u00a4)", "\u00a4 xor 3",
    "today + \u00a4 days", "May 5 + \u00a4 days",
    "lunch was \u00a4 + $5", "\u00a4 + 5 USD", "\u00a4 tip", "average of \u00a4 and 5",
    "half of \u00a4", "double \u00a4", "\u00a4 squared",
    "\u00a4 #a", "\u00a4 + 1 #a", "\u00a4 + 1 #b", "\u00a4 = 2", "\u00a4", "\u00a4 + \u00a4",
    "\u00a4 * \u00a4", "\u00a4 to \u00a4", "sum(\u00a4, \u00a4)", "average of \u00a4 and \u00a4",
    "total", "subtotal", "grand total", "total last 2", "\u00a4 + 1", "\u00a4",
    "\U0001f600 + \u00a4", "\u0446\u0435\u043d\u0430 + \u00a4", "  \u00a4 + 1  ",
    "\u00a4 + 2 * 3", "(\u00a4 + 2) * 3", "\u00a4 - 2 + 1", "-\u00a4 + 1", "\u00a4 \u00d7 2", "\u00a4 \u00f7 2",
    "\u00a4 + 10%", "\u00a4 - 10%", "50% of \u00a4", "200 is what % of \u00a4", "20% off \u00a4",
    "\u00a4 as a fraction", "\u00a4 as a %", "\u00a4 as x of 200", "200 as x of \u00a4", "\u00a4 to 200 as x",
    "\u00a4 to km", "\u00a4 in miles", "\u00a4 EUR to USD", "\u00a4 + 5 km", "\u00a4 - 5 km",
    "\u00a4 * 2 km/h", "\u00a4 / 2 h", "x = if \u00a4 > 0 then 1 else 2", "x = \u00a4 > 2", "x = \u00a4 & 1",
    "\u00a4 == 5", "\u00a4 != 5", "\u00a4 < 10", "not (\u00a4 > 2)", "\u00a4 and true or false",
    "if \u00a4 then 1 else 2", "\u00a4 & 0xF", "\u00a4 | 1 << 2", "0x0F ^ \u00a4", "\u00a4 in binary",
    "\u00a4 as base 10", "\u00a4 in dec", "sqrt(\u00a4) + 1", "round(\u00a4 / 3, 2)",
    "average of \u00a4 and 5", "sum of \u00a4 and 2", "max of \u00a4 and 3", "min of \u00a4 and 3",
    "\u00a4 + 1 #cash", "  \u00a4 #cash", "// \u00a4", "# \u00a4", "--- \u00a4",
    "rand(1, 6) + \u00a4", "\u00a4 + rand(1, 6)", "if rand(1, 6) > 2 then \u00a4 else 1",
    "x = rand(1, 6) + \u00a4", "x = \u00a4 + rand(1, 6)", "rand(1, 6) #tag",
]

def random_ref_sheet(i):
    fmt = pick(["legacy", "west", "east"])
    profile = pick(["empty", "empty", "constants", "metric", "us", "uk"])
    b = Builder()
    n = random.randint(1, 10)
    # Choose source templates in sequence; some are plain, some are token lines.
    src_specs = []
    for j in range(n):
        r = random.random()
        if r < 0.55 or not src_specs:
            name, line = pick(SOURCES)
            b.add(line)
            src_specs.append(name)
        elif r < 0.72:
            # token line built from a random template using available sources
            tpl = pick(REF_TEMPLATES)
            src_indices = []
            out = []
            k = 0
            while k < len(tpl):
                if tpl[k] == "\u00a4":
                    if k + 1 < len(tpl) and tpl[k + 1].isdigit():
                        n2 = int(tpl[k + 1])
                        k += 2
                    else:
                        n2 = 0
                        k += 1
                    # numeral 0/1/2 selects which earlier source when available
                    choice = random.randrange(len(src_specs))
                    if tpl.startswith("\u00a40") or tpl.startswith("\u00a41") or tpl.startswith("\u00a42"):
                        # choose specific pattern based on occurrence order for variety
                        idx = n2 % len(src_specs)
                    else:
                        idx = choice
                    src_indices.append((idx, idx + 1))
                    out.append("\u00a4")
                else:
                    out.append(tpl[k])
                    k += 1
            b.token_line("".join(out), src_indices)
            src_specs.append("tok")
        else:
            # deliberately broken sidecar or forward/missing refs occasionally
            if random.random() < 0.5:
                b.token_line("\u00a4 + 1", [(-1, 1)])
            else:
                b.token_line("\u00a4", [])  # orphan marker
            src_specs.append("broken")
    content, refs = b.finish()
    emit(f"random-ref-{i}", "resolve", fmt, profile, content, refs)

for i in range(8000 if STRESS else 420):
    random_ref_sheet(i)

# ---------------------------------------------------------------- generated token expressions
NUM_UNITS = ["km", "m", "cm", "ft", "kg", "g", "lb", "h", "min", "s", "days", "USD", "EUR", "km/h", "m/s", "m\u00b2", "L"]
CURRENCIES = ["m", "ft", "km", "cm", "USD", "EUR", "kg", "h", "min", "s", "L", "mm", "mph", "km/h"]

def number_literal(fmt):
    if fmt == "west":
        return pick(["1", "2", "7,5", "0,5", "1.234,5", "1,5", "0,25", "-3", "10", "0,1"])
    if fmt == "east":
        return pick(["1", "2", "7,5", "0,5", "1 234,5", "1,5", "0,25", "-3", "10", "0,1"])
    return pick(["1", "2", "7.5", "0.5", "1,234.5", "1.5", "0.25", "-3", "10", "0.1", "1e2"])

def literal(fmt):
    p = random.random()
    if p < 0.24:
        return number_literal(fmt)
    if p < 0.34:
        return pick(["$5", "$1,200", "\u20ac10", "\u00a33", "$0.5"])
    if p < 0.42:
        return number_literal(fmt) + pick(["%", "x"])
    if p < 0.50:
        return pick(["1 h 30 min", "2h30m", "90 min", "5m 3s", "1h", "500ms", "2 h"])
    if p < 0.58:
        return pick(["10 USD", "5 usd", "2 EUR", "3 eur"])
    if p < 0.66:
        return pick(["5 km", "3 m", "10 kg", "2 h", "100 g"])
    if p < 0.72:
        return pick(["0xFF", "0b101", "0o17", "0x10"])
    return pick(["2", "3", "5", "10", "1", "0"])

def fmt_ref(idx):
    return f"[{idx}]"

def rand_expr(avail, depth, fmt):
    p = random.random()
    if depth <= 0 or p < 0.28:
        if random.random() < 0.72:
            return fmt_ref(pick(avail)), [pick(avail)]
        return literal(fmt), []
    if p < 0.42:
        return "(" + rand_expr(avail, depth - 1, fmt)[0] + ")", None
    if p < 0.52:
        a, _ = rand_expr(avail, depth - 1, fmt)
        return pick(["-", "+"]) + a, None
    if p < 0.62:
        fn = pick(["sqrt", "abs", "round", "sum", "max", "min", "avg", "median"])
        args = []
        if fn in ("round",):
            a, _ = rand_expr(avail, depth - 2, fmt)
            return f"round({a}, {pick(['0','1','2'])})", None
        if fn in ("sum", "max", "min", "avg", "median"):
            for _ in range(random.randint(2, 3)):
                a, _ = rand_expr(avail, depth - 2, fmt)
                args.append(a)
        else:
            a, _ = rand_expr(avail, depth - 2, fmt)
            args.append(a)
        return f"{fn}(" + ", ".join(args) + ")", None
    if p < 0.90:
        a, _ = rand_expr(avail, depth - 1, fmt)
        b, _ = rand_expr(avail, depth - 1, fmt)
        op = pick(["+", "-", "*", "/", " + ", " - ", " * ", " / ", " \u00d7 ", " \u00f7 ", " > ", " < ", " == ", " != ", " >= ", " <= ", " and ", " or ", " & ", " | ", " xor ", " mod "])
        return a + op + b, None
    a, _ = rand_expr(avail, depth - 1, fmt)
    return f"if {a} then {rand_expr(avail, depth - 2, fmt)[0]} else {rand_expr(avail, depth - 2, fmt)[0]}", None

def subst_markers(text, avail):
    """Replace [i] placeholders by markers and build the reference list."""
    out = []
    refs = []
    i = 0
    while i < len(text):
        if text[i] == "[":
            j = text.find("]", i)
            if j > i and text[i + 1:j].isdigit():
                idx = int(text[i + 1:j])
                out.append("\u00a4")
                refs.append((idx, idx + 1))
                i = j + 1
                continue
        out.append(text[i])
        i += 1
    return "".join(out), refs

CONV_TARGETS = ["m", "km", "cm", "ft", "miles", "kg", "g", "lb", "USD", "EUR", "h", "min", "s", "m/s", "km/h", "mm", "L"]
DATE_TAIL = ["days", "weeks", "months", "years"]

def generated_expr_sheet(i):
    fmt = pick(["legacy", "legacy", "west", "east"])
    profile = pick(["empty", "empty", "constants", "metric", "us", "uk"])
    b = Builder()
    n_src = random.randint(1, 8)
    names = []
    for _ in range(n_src):
        name, line = pick(SOURCES)
        # occasionally add a derived source line from another line
        if random.random() < 0.18 and names:
            tpl = pick(["\u00a4 + 1", "\u00a4 * 2", "\u00a4 to m", "\u00a4 in EUR", "x = \u00a4", "sqrt(\u00a4)"])
            # use marker placeholder syntax [index] with current source
            idx = random.randrange(len(names))
            text = tpl.replace("\u00a4", f"[{idx}]")
            raw, refs = subst_markers(text, names)
            # references must point at earlier logical lines; sources are line indices
            b.token_line(raw, [(idx, idx + 1) for idx, _ in refs])
            names.append("tok")
        else:
            b.add(line)
            names.append(name)
    n_lines = random.randint(1, 7)
    for _ in range(n_lines):
        avail = list(range(len(names)))
        p = random.random()
        if p < 0.66:
            text, _ = rand_expr(avail, random.randint(1, 3), fmt)
            # sometimes add a percent phrase or conversion pattern
            if random.random() < 0.12:
                text = pick(["20% of ", "half of ", "\u00a4 of 200", "200 + "])
        elif p < 0.73:
            a = random.choice(avail)
            text = pick([
                f"[{a}] is what % of 200", f"[{a}] to 200 as %", f"[{a}] as fraction",
                f"[{a}] is 20% of what", f"20% off [{a}]", f"[{a}] as a percent",
                f"[{a}] as x of 200", f"200 as x of [{a}]",
            ])
        elif p < 0.83:
            a = random.choice(avail)
            target = pick(CONV_TARGETS)
            text = f"[{a}] {pick(['to', 'in'])} {target}"
        elif p < 0.90:
            a = random.choice(avail)
            if random.random() < 0.5:
                text = f"today + [{a}] {pick(DATE_TAIL)}"
            else:
                text = f"May 5 + [{a}] {pick(DATE_TAIL)}"
        elif p < 0.96:
            a = random.choice(avail)
            name = pick(["x", "y", "foo", "bar", "total", "subtotal", "a b", "rate"])
            if random.random() < 0.3:
                text = f"{name} = if [{a}] > 0 then [{a}] else 1"
            else:
                text = f"{name} = [{a}]" + pick(["", " + 1", " * 2", " / 2", " to m", " in EUR"])
        else:
            a = random.choice(avail)
            text = pick([f"[{a}] {pick(['+', '-', '*', '/'])} 2 #tag", f"[{a}] + 1",
                         f"  [{a}]  ", f"\U0001f600 + [{a}]", f"\u0446\u0435\u043d\u0430 + [{a}]"])
        raw, refs = subst_markers(text, avail)
        # a few deliberately forward/missing/orphan refs
        if random.random() < 0.08 and refs:
            refs = [(-1, 1) for _ in refs]
        elif random.random() < 0.06 and refs:
            refs = refs[:-1]  # first marker may be orphaned
        b.token_line(raw, refs)
    content, refs = b.finish()
    emit(f"gen-expr-{i}", "resolve", fmt, profile, content, refs)

for i in range(2000 if STRESS else 200):
    generated_expr_sheet(i)

# ---------------------------------------------------------------- more targeted sheets
MORE_EVAL = {
    "tags-never-change": "price = 5 #note\nprice * 2 #sum #x\ntotal of #sum\nbase = 10\nbase + 5 #sum #report\ntotal of #sum",
    "tag-queries-bad": "5 #a\ntotal of #a #b\ntotal of #a extra\ntotal of\ntotal #a\nsum of #a\ntotal of #1bad",
    "tag-mixed-values": "5 #m\n$7 #m\n3 kg #m\n2 #m\nx = 1 #m\ntrue #m\n50% #m\n1/4 #m\n0xFF #m\ntotal of #m\naverage of #m\ncount of #m\nmedian of #m",
    "tag-dynamic": "rand(1, 6) #x\ntotal of #x\n---\nrand(1, 6) #x\ntotal of #x",
    "tag-nfc": "1 #caf\u00e9\n2 #cafe\u0301\ncount of #caf\u00e9\ncount of #cafe\u0301\ntotal of #cafe\u0301",
    "tag-invalid-list": "1 #1abc\n2 #\n3 #a b\n4 #-lead\n5 #\u0301x\n6 #a\ncount of #a\ntotal of #a",
    "tag-long": "1 #" + "a" * 64 + "\n2 #" + "b" * 65 + "\ncount of #" + "a" * 64,
    "tag-only-contrib": "#x\n#x\n5 #x\ntotal of #x",
    "divider-tag": "1 #x\n--- #x\n2 #x\ntotal of #x",
    "heading-comment-tags": "# h #tag\n// c #tag\n1 #tag\ncount of #tag",
    "subtotal-named-more": "10\n20\nsum = subtotal\nsum + 1\n100\nsum = subtotal + 15%\ngrand total",
    "subtotal-shadow": "subtotal = 5\nsubtotal\nx = subtotal\n10\nsubtotal\nsubtotal\n5\n2",
    "legacy-vs-subtotal": "10\nsubtotal\n20\ntotal\n10\ntotal\n20\nsubtotal",
    "grand-divider": "10\nsubtotal\n---\n20\nsubtotal\ngrand total",
    "subtotal-overflow": "10 ^ 308\n10 ^ 308\nsubtotal\n5\nsubtotal\ngrand total",
    "grand-rounding": "1/3\nsubtotal\n2/3\nsubtotal\ngrand total\nsum = grand total",
    "named-grand-const": "5\nsubtotal\n3\nsubtotal\ntotal = grand total\ngrand total",
    "dyn-lazy": "if false then rand(1, 6) else 5\nif true then rand(1, 6) else 5\n// rand(1, 6)\nrand(1, 6\nx = rand(1, 6)\nx + 1\ntotal",
    "dyn-derived": "rand(1, 6)\nsubtotal\n5\nsubtotal\ngrand total\ns = subtotal\ns + 1",
    "dyn-window": "rand(1, 6)\n5\ntotal last 1\n5\nrand(1, 6)\ntotal last 1\ntotal last 2\ntotal",
    "east-aggregates": "1\u00a0000,5\n2 000,25\ntotal\n50%\nsubtotal + 10%\ngrand total",
    "west-aggregates": "1.000,5\n2.000,25\ntotal\n50%\nsubtotal + 10%\ngrand total",
    "evaluate-ignores-tokens": "5 km to m\n\uFFFC\n\uFFFC + 1",
    "total-command-spaces": "1\n2\n  total  \n1\n2\n\tTOTAL\tlast\t1",
    "tag-query-many-spaces": "5 #a\n  total   of   #a  \n count\t of\t#a ",
    "subtotal-weird-spaces": "5\n  x   =   subtotal + 10%  \n  subtotal   +   10%  ",
    "negative-sums": "-5\n3\ntotal\n-2.5\nsubtotal\n4\nsubtotal + 200%\ngrand total",
    "percent-kind-aggregates": "50%\n1/4\n1.5x\n2\ntotal\nsubtotal",
    "big-overflow-total": "1e308\n1e308\n1\n2\ntotal last 2\ntotal last 4\ntotal",
    "unit-mixed-aggregates": "5 km\n1 h 30 min\n300 m\n2 h\ntotal\nsubtotal\ngrand total",
    "dyn-failed-money-assign": "x = $5\nx = rand(1, 6)\nx = rand(1, 6) + 5\nx = x + rand(1, 6)\nx = sqrt(rand(1, 6))\nx = (rand(1, 6))\nx = 1 + rand(1, 6)\nx + 1",
    "dyn-failed-bool-assign": "x = true\nx = rand(1, 6)\nx = rand(1, 6) + 5\nx = x + rand(1, 6)\nx = sqrt(rand(1, 6))\nx = (rand(1, 6))\nx = 1 + rand(1, 6)\nx and true",
    "dyn-failed-const-assign": "x = $5\nx = rand(1, 6) #tag\ntotal\n\uFFFC",
}
for name, content in MORE_EVAL.items():
    for fmt in (["legacy", "west", "east"] if name in ("percent-kind-aggregates", "big-overflow-total") else ["legacy"]):
        emit("more-" + name, "eval", fmt, "empty", content)
    if name in ("subtotal-named-more", "subtotal-shadow", "total-last-neg" if False else "tag-dynamic"):
        emit("more-" + name + "-const", "eval", "legacy", "constants", content)

def add_ref_case(name, prelude, lines_with_refs, fmt="legacy", profile="empty"):
    """prelude: list of (line or None); lines_with_refs: (text with {}, list of (src_idx,label))."""
    b = Builder()
    for item in prelude:
        if isinstance(item, tuple) and item[0] == "token":
            b.token_line(item[1], item[2])
        else:
            b.add(item)
    for text, refs in lines_with_refs:
        # text uses '¤' markers and refs entries are (source_line_index,label)
        b.token_line(text, refs)
    content, refs = b.finish()
    emit(name, "resolve", fmt, profile, content, refs)

add_ref_case("ref-bare-conversion", ["5 km to m"], [("\u00a4", [(0, 1)])])
add_ref_case("ref-conversion-math", ["5 km to m"], [
    ("\u00a4 * 2", [(0, 2)]), ("\u00a4 + \u00a4", [(0, 3), (0, 4)]), ("\u00a4 \u00f7 \u00a4", [(0, 5), (0, 6)]),
    ("\u00a4 to cm", [(0, 7)]), ("2 * \u00a4", [(0, 8)]),
], fmt="legacy")
add_ref_case("ref-temperature", ["30 C to F"], [
    ("\u00a4 + \u00a4", [(0, 1), (0, 2)]), ("\u00a4", [(0, 3)]), ("\u00a4 to C", [(0, 4)]),
    ("\u00a4 * 2", [(0, 5)]),
], fmt="vermutlich" if False else "legacy")
add_ref_case("ref-chain", ["3 + 3", "5 km to m"], [
    ("\u00a41 * \u00a40", [(1, 2), (0, 1)]),
    ("\u00a40", [(2, 3)]),
], fmt="legacy")
add_ref_case("ref-variable-source", ["x = 12"], [("\u00a4 * 2", [(0, 1)]), ("\u00a4", [(0, 2)])])
add_ref_case("ref-error-source", ["1 / 0"], [("\u00a4", [(0, 1)]), ("\u00a4 + 1", [(0, 2)])])
add_ref_case("ref-ignored-by-evaluate", ["5 km to m"], [])
# bare tokens on aggregate rows
add_ref_case("ref-on-total", ["10", "subtotal"], [("\u00a4", [(1, 2)]), ("\u00a4 + 1", [(1, 3)])])
add_ref_case("ref-on-legacy-total", ["10", "total"], [("\u00a4", [(1, 2)])])
add_ref_case("ref-on-tag-aggregate", ["5 #a", "total of #a"], [("\u00a4", [(1, 2)]), ("\u00a4 * 2", [(1, 3)])])
add_ref_case("ref-on-named-grand", ["5", "subtotal", "3", "subtotal", "g = grand total"], [("\u00a4", [(4, 5)]), ("\u00a4 + 1", [(4, 6)])])
add_ref_case("ref-projection-offset", ["10"], [("\t \u00a4 + 1 #tag", [(0, 1)])])
add_ref_case("ref-projection-offset-two", ["10"], [("\t \u00a4 + 1 #tag", [(0, 1)])])
add_ref_case("ref-tagged-multi", ["5", "7"], [("  \u00a4 + \u00a4 #sum", [(0, 1), (1, 2)]), ("\u00a4 + 1 #sum", [(0, 3)])])
# marker in a tagged line contributes to its tag aggregate
b = Builder(); b.add("5"); b.token_line(" \u00a4 + 1 #a", [(0, 1)]); b.add("total of #a")
content, refs = b.finish(); emit("ref-tagged-contributes", "resolve", "legacy", "empty", content, refs)
# marker in lines with comments/headings/divider only (no token states)
b = Builder(); b.add("5")
for t in ["// \u00a4", "# \u00a4", "--- \u00a4"]:
    b.token_line(t, [(0, 1)])
content, refs = b.finish(); emit("ref-structural-lines", "resolve", "legacy", "empty", content, refs)
# various reference label offsets, marker at end/beginning
b = Builder(); b.add("42")
for t in ["\u00a4", "\u00a4 + 0", "0 + \u00a4", " \u00a4 ", "\u00a4#x", "x\u00a4"]:
    b.token_line(t, [(0, 9)])
content, refs = b.finish(); emit("ref-placement", "resolve", "legacy", "empty", content, refs)

# ---------------------------------------------------------------- total windows with tokens
b = Builder()
src = b.add("10")
b.add("total last 1")
b.token_line("\u00a4 + 1", [(src, 1)])
b.add("total last 2")
b.token_line("\u00a4", [(src, 1)])
b.add("total last 2")
b.add("total last 1")
b.add("total last 3")
content, refs = b.finish(); emit("ref-total-last-window", "resolve", "legacy", "empty", content, refs)

b = Builder()
src = b.add("rand(1, 6)")
b.add("5")
b.token_line("\u00a4", [(src, 1)])
b.add("total last 3")
b.add("total last 4")
content, refs = b.finish(); emit("ref-total-last-dynamic", "resolve", "legacy", "empty", content, refs)

b = Builder()
src = b.add("5")
b.token_line("\u00a4 + 1 #sum", [(src, 1)])
b.add("total last 1")
b.add("total of #sum")
b.add("subtotal")
b.add("grand total")
content, refs = b.finish(); emit("ref-tags-aggregate-flow", "resolve", "legacy", "empty", content, refs)

b = Builder()
src = b.add("5")
b.token_line("x = \u00a4 * 2", [(src, 1)])
b.add("x + 1 #x")
b.add("total of #x")
b.add("subtotal")
b.add("y = subtotal")
b.add("y + 1")
content, refs = b.finish(); emit("ref-assignment-flow", "resolve", "legacy", "empty", content, refs)

emit("tag-decimal-digits", "eval", "legacy", "empty",
     "1 #a\u0661\n2 #a\u00b2\n3 #a1\ncount of #a\u0661\ncount of #a1\ntotal of #a\u0661")
emit("tag-unicode-first", "eval", "legacy", "empty",
     "1 #\u4eac\n2 #\u03b1\u03b2\n3 #\u0301bad\ncount of #\u4eac\ncount of #\u03b1\u03b2\ntotal of #\u4eac")

emit("multiword-named-subtotal", "eval", "legacy", "empty",
     "5\nmy total = subtotal\nmy total + 1\n100\nmy total = subtotal + 10%\ngrand total\nsum of parts = grand total\nsum of parts + 1")
emit("dynamic-name-casing", "eval", "legacy", "empty",
     "Rent = rand(1, 6)\nrent = 5\nRENT + 1\nrent = rand(1, 6)\nRENT = 5\nrent + 1\nrent = rand(1, 6)\nsubtotal\nrent + 1\nrent = 5\nrent + 1")
emit("dynamic-compound-name", "eval", "legacy", "empty",
     "my rent = rand(1, 6)\nmy rent + 1\nmy rent = 5\nmy rent + 1")
emit("aggregate-valid-names", "eval", "legacy", "empty",
     "5\na b = subtotal\nc_d = subtotal\ne f g = subtotal\ny\u00e8 = subtotal\nbad name! = subtotal\nb2 = grand total")

# ---------------------------------------------------------------- named values, collisions, displays
def emit_ref_lines(name, lines, refs_by_line, fmt="legacy", profile="empty"):
    b = Builder()
    for i, text in enumerate(lines):
        if "\uFFFC" in text:
            b.token_line(text, refs_by_line.get(i, []))
        else:
            b.add(text)
    content, refs = b.finish()
    emit(name, "resolve", fmt, profile, content, refs)

ENV_EXPRS = [
    "sqrt(\uFFFC + total)", "\uFFFC + TAX * 100", "\uFFFC + subtotal", "x = \uFFFC + total",
    "x = sqrt(\uFFFC + TAX)", "\uFFFC ^ 2 + total", "\uFFFC + my value",
    "sqrt(\uFFFC + my value)", "sqrt(\uFFFC + my speed)", "average of \uFFFC and total",
    "\uFFFC + grand total", "x = \uFFFC + my value", "sqrt(\uFFFC + \uFFFC + a)",
    "\uFFFC + foo * \uFFFC", "round(\uFFFC + TAX + \uFFFC, 1)", "abs(\uFFFC + my value)",
    "sqrt(\uFFFC + rent)", "\uFFFC + \uFFFC + subtotal", "\uFFFC + flag",
    "max(\uFFFC, \uFFFC) + foo",
]
for profile in ("constants", "empty"):
    for ei, expr in enumerate(ENV_EXPRS):
        lines = ["5", "my value = 7", "my speed = 60 km/h", "a = 3", "foo = 2", "rent = $5",
                 "flag = true", expr]
        # The markers may repeat; couple the first two to different sources.
        marks = expr.count("\uFFFC")
        refs = [(0, 1), (1, 2), (5, 6)][:marks]
        # Substitute the second marker's source marker list just labels; all
        # sources are above the expression line.
        emit_ref_lines(f"env-{profile}-{ei}", lines, {len(lines) - 1: refs},
                       profile=profile)

DATE_EXPRS = [
    "today + \uFFFC days", "today - \uFFFC weeks", "May 5 + \uFFFC days",
    "May 5 - \uFFFC months", "May 5 + \uFFFC years", "today + \uFFFC",
    "May 5 + \uFFFC days + 1", "today + 2 days + \uFFFC days",
    "May 5 + \uFFFC days + 2 weeks", "May 5, 2027 + \uFFFC days",
    "May 5 + \uFFFC\uFFFC days", "May 5 + \uFFFC%", "today + 1 \uFFFC",
    "today +\uFFFC days", "today + \uFFFC days #tag", "today + \uFFFC days +",
    "May 5 + \uFFFC.5 days",
]
for src_i, src in enumerate(["5", "0", "-4", "1.5", "1/2", "20%", "$5", "true", "5 km", "May 5", "0xFF", "1 +"]):
    for ei, expr in enumerate(DATE_EXPRS):
        refs = [(0, 1), (0, 2)][:expr.count("\uFFFC")]
        emit_ref_lines(f"date-{src_i}-{ei}", [src, expr], {1: refs})

PHRASE_EXPRS = [
    "x = average of \uFFFC and 5", "x = square root of \uFFFC", "total = sum of \uFFFC and 2",
    "x = 20% of \uFFFC", "x = half of \uFFFC", "average of \uFFFC and 5", "x = \uFFFC squared",
    "x = \uFFFC plus 2", "x = double \uFFFC", "x = \uFFFC divided by 2", "x = \uFFFC times 3",
    "x = \uFFFC minus 1", "x = if \uFFFC > 2 then 10 else 20",
]
for src_i, src in enumerate(["5", "20%", "$5", "5 km", "1.5x", "1/3", "true"]):
    for ei, expr in enumerate(PHRASE_EXPRS):
        emit_ref_lines(f"phrase-{src_i}-{ei}", [src, expr], {1: [(0, 1)]})

# Currencies and large magnitudes exercise token display formatting per context.
MONEY_DISPLAY_SOURCES = [
    "1000.555 JPY", "$1234567.891", "-$1234.5", "\u20ac0.005", "$1e17", "1e17 USD",
    "1234.5 KWD", "0.00012345", "100000", "999999.999", "-0.005 USD", "5 CHF", "\u00a31000000",
    "1234567.89 RUB", "\u20ac1.234,56",
]
for fmt in ("legacy", "west", "east"):
    for i, src in enumerate(MONEY_DISPLAY_SOURCES):
        emit_ref_lines(f"money-display-{fmt}-{i}", [src, "\uFFFC"], {1: [(0, 1)]}, fmt=fmt)

# More dynamic reassignments and name casing.
DYNAMIC_ASSIGN_SHEETS = [
    "x = $5\nx = 5", "x = true\nx = 5", "x = $5\nx = rand(1, 6)", "x = true\nx = rand(1, 6)",
    "x = true\nx = x + rand(1, 6)", "x = $5\nx = x + rand(1, 6)",
    "x = $5\nx = rand(1, 6) + $5", "x = 5 km\nx = rand(1, 6)",
    "Rent = rand(1, 6)\nrent = 5\nRENT + 1", "rent = rand(1, 6)\nRENT = 5\nrent + 1",
    "rent = rand(1, 6)\nrent = 5\nrent + 1", "rent = rand(1, 6)\nsubtotal\nrent + 1\nrent = 5\nrent + 1",
    "my rent = rand(1, 6)\nmy rent + 1\nmy rent = 5\nmy rent + 1",
]
for i, content in enumerate(DYNAMIC_ASSIGN_SHEETS):
    emit(f"dynamic-assign-{i}", "eval", "legacy", "empty", content)
