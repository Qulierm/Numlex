# Numlex Desktop

The Numlex notepad calculator for Windows, Linux and macOS, written in Rust.
The [native macOS app](https://github.com/Qulierm/Numlex) stays a separate
product in Swift, and its answers are the reference for this one.

**Status: early, but it runs.** The window has sheets in folders, an editor with
answers, links between lines, settings and six languages.

| Part | State |
| --- | --- |
| Numbers, regional separators, display formatting | ported |
| Tokenizer, expression parser, functions, booleans | ported |
| Units, custom units, quantity algebra, conversion lines, currency symbols | ported |
| Single lines: variables, mixed units, percentages, money, integers, conditions, arithmetic in words, calendar dates | ported |
| Sheets: headings, comments, tags, inline totals, subtotals, grand totals, tag aggregates, linked answers | ported |
| Time zones, clock times, timestamps, timecodes, timespans, holidays, work calendar | ported |
| Finance: investments, loans, sales tax, income tax, inflation | ported |
| Weather, places, coordinates, DMS | ported |
| Windows (several, shared sheets), application menu, Quick Calculator, sheet dragging (folder and Finder), storage, exchange rates, six languages | works |
| Settings: formatting while typing, paste, number formats, total, fonts and colors, constants, custom units, dates and times, tax, app icon, Quick Calculator, updates | works |
| Installers | macOS app and DMG build (unsigned); Windows and Linux not started |

[NOT_IMPLEMENTED.md](NOT_IMPLEMENTED.md) lists every missing feature and setting, in
Russian.
[AGENTS.md](AGENTS.md) explains how to work on the code.

## Layout

- `crates/numlex-core`: the engine. It knows nothing about windows.
- `crates/numlex-shell`: saved sheets, exchange rates and the requests of the
  window. It knows nothing about Tauri.
- `app`: the window, in TypeScript with CodeMirror. `app/src-tauri` is the thin
  Tauri program around it.
- `resources`: offline catalogs, copied unchanged from Numlex 5.0.1.
- `tools/golden`: records answers from the Swift engine.
- `tools/units.py`: generates the unit tables from the Swift catalog.

## Run

With Rust, Node and the [Tauri prerequisites](https://tauri.app/start/prerequisites/):

```sh
cd app
npm install
npm run tauri dev
```

`npm run tauri build` makes the app. `--data-dir <dir>` or `NUMLEX_DATA_DIR`
keeps a test run away from your own sheets.

Update checks read a small JSON manifest with `version` and `url` fields from
`https://numlex.tech/desktop/latest.json`; set `NUMLEX_UPDATE_URL` to use another
HTTPS manifest.

The window also works in a browser, with the same engine behind it:

```sh
cargo run -p numlex-shell --example serve /tmp/numlex-sheets
npm --prefix app run dev
```

## Design

The layout, the way of working and the colors follow the macOS app. The controls
are our own and strict, after Headless UI: flat translucent fills and thin
lines.

## Tests

```sh
cargo test
npm --prefix app test
```

`tests/golden.rs` replays answers recorded from Numlex 5.0.1. The repository
holds samples. To check full recordings, check out tag `5.0.1` of the Swift app,
apply `tools/golden/engine.patch` and add the Swift files of `tools/golden` as an
executable target `Golden` that depends on `NumlexCore`. The patch marks the
temporal, finance, weather and geography lanes as unported so the general
recordings skip them (their own recordings follow), and fixes the bugs listed
below. Then:

```sh
python3 tools/golden/corpus.py <numlex>/Tests/NumlexTestKit corpus.txt
(cat corpus.txt; python3 tools/golden/lines.py 40000) > lines.txt
python3 tools/golden/sheets.py > sheets.txt
mkdir golden
swift run Golden corpus.txt > golden/expressions.tsv
swift run Golden corpus.txt units > golden/units.tsv
swift run Golden lines.txt lines > golden/lines.tsv
swift run Golden sheets.txt sheets > golden/sheets.tsv
swift run Golden sheets.txt view > golden/view.tsv
swift run Golden lines.txt typing > typing.tsv
swift run Golden lines.txt notations > notations.tsv
for name in typing notations; do
  python3 tools/golden/typing.py $name.tsv 9999999 > golden/$name.tsv
done
swift run Golden <repository>/tools/golden/finance_cases.tsv finance > golden/finance.tsv
swift run Golden <repository>/tools/golden/geo_cases.tsv geo > golden/geo_weather.tsv
swift run Golden <repository>/tools/golden/geo_cases.tsv geospans > golden/geo_spans.tsv
NUMLEX_GOLDEN=$PWD/golden cargo test
```

Temporal answers have their own recording, `tests/golden/temporal.tsv`, made with
`tools/golden/temporal.py` and the Swift recorder `tools/golden/temporal.swift`
(put it in an executable target `TemporalGolden`):

```sh
python3 tools/golden/temporal.py > tools/golden/temporal_corpus.tsv
swift run TemporalGolden tools/golden/temporal_corpus.tsv > golden/temporal.tsv
```

`tools/golden/sheets.py 17 stress` makes a larger seed-17 sheet corpus for
longer checks; its cases are recorded the same way. `tools/golden/links.py 1
40000 lines.txt` mixes the random lines with totals, tags and links, which finds
cases nobody thought of. A few Swift 5.0.1 quirks in the token routes are
deliberately mirrored so the recordings stay exact; the comments beside those
paths in `reference.rs` explain why.

This engine differs from Swift 5.0.1 on purpose in four places:

- A percent phrase where a digit follows a link directly crashes Swift. Here it
  is an invalid reference.
- With a space as the thousands separator, Swift reads `5 km + 300 m` as
  300000005. Here it is 5.3 km.
- With regional separators, Swift does not color numbers.
- Swift copies negative money as `$-5.00`. Here it is `-$5.00`.

One platform limitation: `chrono-tz` stops its DST tables after 2099, while
Foundation keeps applying the last rule. Timezone results through 2099 match;
far-future summer timestamps can differ by an hour.

## License

[MIT](LICENSE)
