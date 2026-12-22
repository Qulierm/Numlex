<div align="center">
  <img src="app/src-tauri/icons/app-icon-dark-mac.png" width="96" height="96" alt="Numlex Desktop icon" />
  <h1>Numlex Desktop</h1>
  <p>A multifunctional notepad-based calculator for Windows, Linux and macOS — written in Rust &amp; Tauri.</p>
  <p>
    <a href="https://github.com/Qulierm/Numlex/actions/workflows/build-windows.yml"><img src="https://github.com/Qulierm/Numlex/actions/workflows/build-windows.yml/badge.svg" alt="Build Windows" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="MIT License" /></a>
    <img src="https://img.shields.io/badge/rust-workspace-orange.svg" alt="Rust" />
    <img src="https://img.shields.io/badge/tauri-2.x-24C8DB.svg" alt="Tauri 2" />
    <img src="https://img.shields.io/badge/languages-6-informational.svg" alt="6 languages" />
  </p>
  <p>
    <a href="https://numlex.tech">Website</a> ·
    <a href="https://numlex.tech/docs/">Docs</a> ·
    <a href="https://github.com/Qulierm/Numlex/tree/swift-5">Swift 5.0.1 archive</a> ·
    <a href="https://github.com/Qulierm/Numlex/actions">Windows Builds</a>
  </p>
</div>

---

Numlex is now built in Rust &amp; Tauri for Windows, Linux and macOS. The previous native macOS Swift **5.0.1** codebase is preserved on the [`swift-5`](https://github.com/Qulierm/Numlex/tree/swift-5) branch (and tag [`5.0.1`](https://github.com/Qulierm/Numlex/releases/tag/5.0.1)) and remains the behavioral reference for answers.

## Highlights

- **Notepad-first math**: type naturally with headings, comments, tags, variables, inline totals, subtotals, grand totals and linked answers that update live.
- **Units, currencies & conversions**: full unit algebra, custom units, regional separators, currency symbols and cached exchange rates (`open.er-api.com`).
- **Time, dates & finance**: time zones, custom aliases, clock times, timestamps, timecodes, timespans, work calendars/holidays, loans, investments, sales tax, income tax and inflation.
- **Weather, places & coordinates**: live lookups via `open-meteo.com` with offline caching and DMS coordinate math.
- **Sheets, folders & multi-window sync**: organize sheets into folders with custom icons, drag sheets to folders or Finder/Explorer as `.nlx`, share live state across multiple windows.
- **Quick Calculator & customization**: global shortcut popup, six languages (EN, RU, DE, FR, IT, ZH), light/dark/auto themes, live **Styling** preview with one-click color controls and saved color presets.

## Status

**Early, usable, actively polished.**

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
| Windows (several, shared sheets), Quick Calculator, custom folder icons, saved color presets, sheet drag-out, storage, exchange rates, six languages | works |
| Settings: formatting while typing, paste, number formats, total, fonts and colors, constants, custom units, dates and times, tax, app icon, Quick Calculator, About & updates | works |
| Installers | macOS app and DMG build (unsigned); Windows `.exe` and NSIS built via GitHub Actions; Linux not started |

See [NOT_IMPLEMENTED.md](NOT_IMPLEMENTED.md) (in Russian) for remaining gaps and [AGENTS.md](AGENTS.md) for architecture and contributor conventions.

## Architecture

Dependencies flow one way: `numlex-core` ← `numlex-shell` ← `app/src-tauri`.

- `crates/numlex-core` — pure calculation engine (text in, typed answers out).
- `crates/numlex-shell` — saved sheets, exchange rates, lookup caches and JSON request worker.
- `app` — TypeScript + CodeMirror 6 UI (no framework). `app/src-tauri` is the thin Tauri 2 shell.
- `resources` — offline catalogs copied unchanged from Numlex 5.0.1 and verified by SHA-256 checksums.
- `tools/golden` — Swift and Python tools for recording golden answers from Numlex 5.0.1.
- `tools/units.py` — generates the unit tables from the Swift catalog.

## Run & Build

Prerequisites: Rust, Node.js and the [Tauri prerequisites](https://tauri.app/start/prerequisites/).

```sh
cd app
npm install
npm run tauri dev
```

Build a production bundle:

```sh
cd app
npm run tauri build
```

Use `--data-dir <dir>` or `NUMLEX_DATA_DIR` to keep test runs separate from your own sheets.

Update checks read a JSON manifest (`version`, `url`) from `https://numlex.tech/desktop/latest.json` (override with `NUMLEX_UPDATE_URL`).

You can also run the UI in a browser backed by the same Rust engine:

```sh
cargo run -p numlex-shell --example serve /tmp/numlex-sheets
npm --prefix app run dev
```

### Windows Builds

The [Build Windows](.github/workflows/build-windows.yml) workflow compiles both a portable `numlex-desktop.exe` and an NSIS installer on `windows-latest` (preserving LF line endings so embedded `resources/*` SHA-256 checksums stay valid).

## Design

The layout, behavior and syntax colors follow Numlex for macOS. Controls are flat and restrained with subtle translucent glass surfaces, crisp hairlines, a calm cool-neutral light theme (to avoid harsh pure-white glare), and neutral dark surfaces.

## Tests & Golden Recordings

```sh
cargo test --workspace
cd app && npx tsc --noEmit && npm test
```

`tests/golden.rs` replays answers recorded from Numlex 5.0.1. The repository holds samples. To check full recordings, check out tag `5.0.1` of the Swift app, apply `tools/golden/engine.patch` and add the Swift files of `tools/golden` as an executable target `Golden` that depends on `NumlexCore`. The patch marks the temporal, finance, weather and geography lanes as unported so the general recordings skip them (their own recordings follow), and fixes the bugs listed below. Then:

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

Temporal answers have their own recording, `tests/golden/temporal.tsv`, made with `tools/golden/temporal.py` and the Swift recorder `tools/golden/temporal.swift` (put it in an executable target `TemporalGolden`):

```sh
python3 tools/golden/temporal.py > tools/golden/temporal_corpus.tsv
swift run TemporalGolden tools/golden/temporal_corpus.tsv > golden/temporal.tsv
```

`tools/golden/sheets.py 17 stress` makes a larger seed-17 sheet corpus for longer checks; its cases are recorded the same way. `tools/golden/links.py 1 40000 lines.txt` mixes the random lines with totals, tags and links, which finds cases nobody thought of. A few Swift 5.0.1 quirks in the token routes are deliberately mirrored so the recordings stay exact; the comments beside those paths in `reference.rs` explain why.

### Intentional Differences from Swift 5.0.1

- A percent phrase where a digit follows a link directly crashes Swift. Here it is an invalid reference.
- With a space as the thousands separator, Swift reads `5 km + 300 m` as `300000005`. Here it is `5.3 km`.
- With regional separators, Swift does not color numbers.
- Swift copies negative money as `$-5.00`. Here it is `-$5.00`.
- Light theme uses a calm cool-neutral off-white (`#f0f1f3` / `#e4e6ea`) instead of pure `#ffffff`.
- Extra desktop-only features: custom folder icons, saved color presets, and an in-app sidebar menu button on Windows/Linux instead of a legacy Win32 menu bar.

One platform limitation: `chrono-tz` stops its DST tables after 2099, while Foundation keeps applying the last rule. Timezone results through 2099 match; far-future summer timestamps can differ by an hour.

## License

[MIT](LICENSE)
