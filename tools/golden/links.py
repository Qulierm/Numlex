"""Sheets of random lines from a file, mixed with totals, tags and links.
Usage: links.py <seed> <count> <lines.txt>"""
import random, sys
seed, n, src = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]
random.seed(seed); pick = random.choice; M = "\ufffc"
pool = [l for l in open(src, encoding="utf-8").read().split("\n") if l.strip() and "\t" not in l and "\\" not in l]
simple = ["10", "20.5", "$5", "€30", "5 km", "300 m", "2 h 30 min", "15%", "1/3 as fraction", "0xFF", "x = 4", "price = $20", "my rate = 12%", "march 5",
          "true", "3 kg", "rent = 5 apple", "5 > 3", "0", "-7", "1,234.5", "half of 9", "100 usd in eur", "CHF 5", "what", "2 to 3 as x", "1e300", "lunch 12"]
struct = ["total", "Total:", "subtotal", "subtotal + 10%", "subtotal - 5%", "grand total", "total last 2", "my total = subtotal", "t = total", "---", "", "# Head", "// note",
          "total of #food", "average of #food", "count of #Food", "median of #a-b", "sum = total of #food", "total * 2", "x + 1", "price * 2", "my rate of 50", "rand(1, 6)", "random number between 1 and 9", "total of #none", "r = rand(1, 6)", "r + 1", "hello r", "#2x off", "TAX of 50"]
link = ["@", "@ + 1", "@ + @", "@ * 2", "@ / @", "@ in m", "@ to usd", "@ in hex", "10% of @", "@ + 15%", "y = @", "y = @ * 2", "sqrt(@)", "@^2", "@ > 3", "if @ > 2 then @ else 1", "sum(@, @)",
        "average of @ and @", "half of @", "-@", "(@ + 2) * 3", "@ & 3", "@ + 5 km", "$5 + @", "@ + 2 days", "@ as % of @", "@ of 50", "@%", "@ @", "lunch @", "@ #food", "@ km", "@k", "2@", "price + @",
        "x * @", "total + @", "@ - @", "round(@, 1)", "max(@, 5)", "@ per 2", "@ × €2", "@ mod 3", "not @", "@ / 0", "3 @", "@ is what % of @", "@ in min", "@ as fraction", "my rate * @", "@, 5", "word @ + 2 #food"]
seen = 0
for _ in range(n):
    lines, refs, at = [], [], 0
    for i in range(random.randint(2, 9)):
        r = random.random()
        if i and r < .45:
            form = pick(link)
            if random.random() < .12: form = pick(pool).replace(pick("0123456789"), "@", 1)
            line = ""
            for c in form:
                if c == "@":
                    if random.random() < .97:
                        src_i = random.choice([random.randrange(i)] * 12 + [i, i + 1, -1])
                        refs.append((src_i, src_i + 1 if src_i >= 0 else 1, at + len(line.encode("utf-16-le")) // 2))
                    line += M
                else: line += c
        elif r < .65: line = pick(struct)
        elif r < .85: line = pick(simple)
        else: line = pick(pool)
        if random.random() < .12: line += pick([" #food", " #Food #a-b", " #a-b", " #x1"])
        lines.append(line); at += len(line.encode("utf-16-le")) // 2 + 1
    mode = "resolve" if random.random() < .85 else "eval"
    if mode == "eval": refs = []
    fmt = pick(["legacy", "legacy", "na", "west", "east"])
    prof = pick(["empty", "empty", "constants", "metric", "us", "uk"])
    seen += 1
    print("\t".join([f"m{seed}-{seen}", mode, fmt, prof, "\\n".join(lines), ";".join(",".join(map(str, r)) for r in refs)]))
