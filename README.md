# Numlex Desktop

The Numlex notepad calculator for Windows, Linux and macOS, written in Rust.
The [native macOS app](https://github.com/Qulierm/Numlex) stays a separate
product in Swift, and its answers are the reference for this one.

**Status: early port, not usable yet.** There is no window so far, only the
engine. It answers single lines and whole sheets, including totals and linked
answers.

| Part | State |
| --- | --- |
| Numbers, regional separators, display formatting | ported |
| Tokenizer, expression parser, functions, booleans | ported |
| Units, custom units, quantity algebra, conversion lines, currency symbols | ported |
| Single lines: variables, mixed units, percentages, money, integers, conditions, arithmetic in words, calendar dates | ported |
| Sheets: headings, comments, tags, inline totals, subtotals, grand totals, tag aggregates, linked answers | ported |
| Time zones, clock times, timecodes, work calendar, finance, weather, places, coordinates | not started |
| Storage, settings, six languages, interface (Tauri) | not started |

## Layout

- `crates/numlex-core`: the engine. It knows nothing about windows.
- `resources`: offline catalogs, copied unchanged from Numlex 5.0.1.
- `tools/golden`: records answers from the Swift engine.
- `tools/units.py`: generates the unit tables from the Swift catalog.

## Tests

```sh
cargo test
```

`tests/golden.rs` replays answers recorded from Numlex 5.0.1. The repository
holds samples. To check full recordings, add the Swift files of `tools/golden`
to a checkout of the Swift app as an executable target that depends on
`NumlexCore`. In its `evalLineTyped`, set a global `unportedLane = true` wherever
a lane from the "not started" rows returns an answer, so that those lines are
left out. Then:

```sh
python3 tools/golden/corpus.py <numlex>/Tests/NumlexTestKit corpus.txt
(cat corpus.txt; python3 tools/golden/lines.py 40000) > lines.txt
python3 tools/golden/sheets.py > sheets.txt
mkdir golden
swift run Golden corpus.txt > golden/expressions.tsv
swift run Golden corpus.txt units > golden/units.tsv
swift run Golden lines.txt lines > golden/lines.tsv
swift run Golden sheets.txt sheets > golden/sheets.tsv
NUMLEX_GOLDEN=$PWD/golden cargo test
```

`tools/golden/sheets.py 17 stress` makes a larger seed-17 sheet corpus for
longer checks; its cases are recorded the same way. `tools/golden/links.py 1
40000 lines.txt` mixes the random lines with totals, tags and links, which finds
cases nobody thought of. Swift 5.0.1 crashes on a percent phrase where a digit
follows a link directly; this engine answers "Invalid reference" instead, so
leave such sheets out. A few Swift 5.0.1 quirks
in the token routes are deliberately mirrored so the recordings stay exact;
the comments beside those paths in `reference.rs` explain why.

## License

[MIT](LICENSE)
