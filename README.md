# Numlex Desktop

The Numlex notepad calculator for Windows, Linux and macOS, written in Rust.
The [native macOS app](https://github.com/Qulierm/Numlex) stays a separate
product in Swift, and its answers are the reference for this one.

**Status: early port, not usable yet.** There is no window so far, only the
first layer of the engine.

| Part | State |
| --- | --- |
| Numbers, regional separators, display formatting | ported |
| Tokenizer, expression parser, functions, booleans | ported |
| Units, currencies, dates, time zones, finance phrases | not started |
| Sheets, totals, linked answers, storage | not started |
| Interface (Tauri) | not started |

## Layout

- `crates/numlex-core`: the engine. It knows nothing about windows.
- `resources`: offline catalogs, copied unchanged from Numlex 5.0.1.
- `tools/golden`: records answers from the Swift engine.

## Tests

```sh
cargo test
```

`tests/golden.rs` replays answers recorded from Numlex 5.0.1. The repository
holds a sample. To check a full recording, add `tools/golden/main.swift` to a
checkout of the Swift app as an executable target that depends on
`NumlexCore`, then:

```sh
python3 tools/golden/corpus.py <numlex>/Tests/NumlexTestKit corpus.txt
swift run Golden corpus.txt > golden.tsv
NUMLEX_GOLDEN=$PWD/golden.tsv cargo test
```

## License

[MIT](LICENSE)
