"""Makes up lines that mix every kind of value with the names of lines.swift."""
import random, sys

random.seed(int(sys.argv[2]) if len(sys.argv) > 2 else 5)
pick = random.choice
NUMBERS = ["0", "1", "2", "3", "7.5", "0.1", "1,234.5", "1.234,5", "1 234", "-4", "12", "100", "1e3", "5k", "2M", "1/3", "0xFF", "3 thousand"]
MONEY = ["$5", "$1,200", "€30", "40 EUR", "5 usd", "£2.50", "$3k", "CHF 5", "100 ₽", "$-4", "$.5", "12 rub"]
UNITS = ["km", "m", "cm", "ft", "kg", "g", "lb", "L", "ml", "h", "min", "s", "days", "weeks", "km/h", "m/s", "m²", "m^2", "kg/m³", "MB", "GB", "C", "°F",
         "px", "inches", "nautical miles", "kWh", "W", "N", "Pa", "apple", "crate", "Sprint", "big one", "cup", "cups", "hours", "minutes", "USD/h", "mm"]
DURATIONS = ["1 h 30 min", "2h30m", "1h", "90 min", "1 day 2 h", "5m 3s", "1h30", "3 weeks 2 days", "1.5h 10 min", "10 s 5 ms", "2hr"]
PERCENTS = ["5%", "20 %", "12.5%", "rate", "ratio", "0%", "-10%", "250%", "15 percent", "2x"]
NAMES = ["price", "a", "rate", "flag", "rent", "euros", "dist", "time", "mask", "unit price", "net pay", "ratio", "third part", "my speed", "цена", "TAX",
         "Price", "Unit  Price", "RENT", "off", "zero", "unknown", "is open", "total"]
WORDS = ["lunch", "dinner", "was", "tip", "people", "apples", "for", "the", "of", "per", "at", "each", "bought", "and", "or", "not", "then", "pi", "sqrt", "pm"]
OPS = [" + ", " - ", " * ", " / ", "+", "-", "*", "/", " × ", " ÷ ", "^", " of ", " per ", " plus ", " minus ", " times ", " divided by ", " & ", " | ", " xor ",
       " << ", " % ", " mod ", " > ", " <= ", " == ", " != ", " and ", " or ", " && "]
PERCENT_FORMS = ["{p} of {v}", "{p} on {v}", "{p} off {v}", "{v} is {p} of what", "{v} is {p} off what", "{v} is {p} on what", "{v} is what % of {v}",
    "{v} is what percent off {v}", "{v} is what percentage on {v}", "{v} as % of {v}", "{v} as a percent of {v}", "{v} to {v} is what %", "{v} to {v} as %",
    "{v} as fraction", "{v} as a fraction", "{v} as %", "{v} as a percentage", "{v} as x of {v}", "{v} as multiplier of {v}", "{v} to {v} as multiple",
    "{v} to {v} as x", "{p} is {v}, what is {v}", "if {v} is {p}, what is {v}", "{v} + {p}", "{v} - {p}", "{v} / {v} %", "{p} of", "{p} off", "{v} as % of",
    "{v} is what % of", "({p} of {v}) + {v}", "{p} of {v} + {v}", "{p} + {p}", "{p} of {p}", "{v} × {p}"]
MATH = ["square root of {v}", "cube root of {v}", "{v} squared", "{v} cubed", "half of {v}", "two thirds of {v}", "double {v}", "average of {v}, {v} and {v}",
    "sum of {v} and {v}", "product of {v}; {v}", "max {v} and {v}", "the largest of {v}, {v}", "difference between {v} and {v}", "add {v} to {v}", "subtract {v} from {v}",
    "multiply {v} by {v}", "divide {v} by {v}", "round {v} to 2 decimal places", "{v} rounded to the nearest ten", "round {v} to nearest hundred", "{v} plus {v} times {v}",
    "{v} to the power of 2", "3rd root of {v}", "log base 2 of {v}", "natural log of {v}", "sine of {v}", "what is {v} plus {v}?", "calculate half of {v}", "a third of {v}",
    "median of {v}, {v}, {v}", "standard deviation of {v}, {v}", "count of {v}, {v}", "absolute value of {v}", "{v} percent of {v}", "{v} minus half of {v}",
    "smallest of {v} and {v} squared", "twice {v} plus {p}", "avg of {p}, {p}", "sum of {p} and {p}", "the square of {v} minus {v}", "{v} times the sum of {v} and {v}",
    "random number between {v} and {v}", "half {v}", "quarter of", "root of {v}", "mean {v} and {v}", "{v} multiplied by {v}, rounded"]
SENTENCES = ["lunch was {m} + {p} tip", "{m} × {n} people", "{m}/h × {n} hours", "{m} per hour * {n} h", "{m} for {n} days", "{n} kg at {m} per lb", "{n} {u} at {m} per {u}",
    "{q} in {q}", "{q} in {u}", "{v} to {u}", "{v} in {u}", "{n} {u} as {u}", "{n} cups of flour in g", "{n} g of brown sugar in cups", "{n} kg of {w} in L", "{n} px in cm at 300 ppi",
    "{n} cm in px at {n} ppi", "{n} px at {n} ppi in {u}", "{m} in EUR", "{m} to usd", "rent in EUR", "rent to usd", "euros in {u}", "dist in miles", "time in min", "{q} + {q} in {u}",
    "({q} + {q}) / {n}", "{q} × {m}", "{q} × {m}/h", "if {v} > {v} then {v} else {v}", "if {v} < {v} then {q} else {m}", "{v} if {v} > {v}", "if flag then {v}", "{v} unless flag",
    "{v} > {v} and {v} < {v}", "not {v} > {v}", "flag and is open", "{v} in hex", "{v} to binary", "{v} as octal", "0b101 & {v}", "mask | {n}", "mask << 2", "~mask", "0xFF + {n}",
    "{n} {w} + {n} {w}", "{w} {v} {w}", "{v}.", "{m} and {m}", "today + {n} days", "{n} days ago", "march 5 + 2 weeks", "days between march 5 and april 1", "{q} - {d}", "{d} × {n}",
    "{d} + {d}", "{d} to {u}", "{d} in min", "{d} / {q}", "{n} {u} + {p}", "-{q}", "+{q}", "({q})", "{q}", "{d}", "{v}", "{q}^2", "{q} {q}", "{q} of {v}", "{n} {u}/{u} * {q}"]

def value():
    return pick([lambda: pick(NUMBERS), lambda: pick(NUMBERS), lambda: pick(MONEY), lambda: pick(NAMES), quantity, lambda: pick(DURATIONS), lambda: pick(PERCENTS)])()

def quantity():
    return pick(NUMBERS) + pick([" ", " ", " ", ""]) + pick(UNITS)

PARTS = {"v": value, "q": quantity, "n": lambda: pick(NUMBERS), "m": lambda: pick(MONEY), "p": lambda: pick(PERCENTS), "u": lambda: pick(UNITS), "d": lambda: pick(DURATIONS), "w": lambda: pick(WORDS)}

def fill(form):
    for key, part in PARTS.items():
        while "{" + key + "}" in form:
            form = form.replace("{" + key + "}", part(), 1)
    return form

def chain():
    line = value()
    for _ in range(random.randint(1, 4)):
        line += pick(OPS) + pick([value, value, value, lambda: "(" + chain() + ")", lambda: pick(WORDS) + " " + value()])()
    return line

def expression():
    return pick([chain, chain, lambda: fill(pick(PERCENT_FORMS)), lambda: fill(pick(MATH)), lambda: fill(pick(SENTENCES))])()

def noise(line):
    i = random.randrange(len(line) + 1)
    return pick([line[:i] + pick("()+-*/%.,=$ ^!xk#<>&²") + line[i:], line[:i] + line[i + 1:], line.upper(), line.replace(" ", "  "), " " + line + " "])

LEFTS = ["x", "price", "my total", "rent", "TAX", "new name of it", "2x", "цена", "of", "a b", "flag", ""]
lines = {}
while len(lines) < int(sys.argv[1]):
    line = expression()
    if random.random() < 0.2:
        line = pick(LEFTS) + pick([" = ", "=", " =  "]) + line
    if random.random() < 0.15:
        line = noise(line)
    if line.strip() and len(line) < 160:
        lines[line] = None
print("\n".join(lines))
