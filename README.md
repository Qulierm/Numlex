# Numlex Desktop

The Numlex notepad calculator for Windows, Linux and macOS, written in Rust.
The [native macOS app](https://github.com/Qulierm/Numlex) stays a separate
product in Swift, and its answers are the reference for this one.

**Status: early port, not usable yet.** There is no window so far, only the
engine, and it answers single lines rather than whole sheets.

| Part | State |
| --- | --- |
| Numbers, regional separators, display formatting | ported |
| Tokenizer, expression parser, functions, booleans | ported |
| Units, custom units, quantity algebra, conversion lines, currency symbols | ported |
| Single lines: variables, mixed units, percentages, money, integers, conditions, arithmetic in words, calendar dates | ported |
| Time zones, clock times, timecodes, work calendar, finance, weather, places, coordinates | not started |
| Sheets, totals, linked answers, storage | not started |
| Interface (Tauri) | not started |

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
mkdir golden
swift run Golden corpus.txt > golden/expressions.tsv
swift run Golden corpus.txt units > golden/units.tsv
swift run Golden lines.txt lines > golden/lines.tsv
NUMLEX_GOLDEN=$PWD/golden cargo test
```

## License

[MIT](LICENSE)
