"""Samples the recordings of `typing.swift`: typing.py <recording> <rows>.

Leaves out what Numlex Desktop does differently on purpose:
- the Swift app writes `5 usd < = 3 usd`, which breaks the comparison;
- it carries wrongly when a mantissa rounds up (999999 is `0e+6`);
- it keeps the point of `0.##` when there are no decimals, and the sign in
  front of a zero;
- it shows the currency of a pattern for values that are no money;
- it does not group a number after a space where spaces group thousands;
- it rounds 1.5e-07 up to `2e-7`, though the stored value is below the half;
- it reads fractions and spaced thousands with units differently in regional
  formats.
Lines of lanes that are not ported yet (times, loans, places) are left out too.
"""
import random
import re
import sys

rows = []
for row in open(sys.argv[1], encoding="utf-8").read().splitlines():
    api, region, text, answer = row.split("\t")
    if api == "typing":
        skip = re.search(
            r"[<>!=]=|after \d|^(time|date) in|as +%|-by-|between  |of  rate|^1/3 |^\+?1 234|^2\.3522|3rd root", text)
        skip = skip or region == "east" and re.search(r"[ -]\d{4}|\d{1,3} \d{3}", text)
    elif api.startswith("pattern"):
        has_point = re.search(r"\d[.,][‰%]?$", answer) and api != "pattern 0."
        is_zero = text != "0.0" and not re.search(r"[1-9]", answer)
        skip = has_point or is_zero or "¤" in api
    else:
        value = re.match(r"-?([0-9]*)", answer)[1]
        wide = api.startswith("engineering")
        skip = api[:3] in ("sci", "eng") and (int(value or 0) >= (1000 if wide else 10) or re.match(r"-?(0+|inf)e", answer))
        skip = skip or (api, text) == ("scientific0", "1.5e-07")
    if not skip:
        rows.append(row)
random.seed(5)
print("\n".join(random.sample(rows, min(int(sys.argv[2]), len(rows)))))
