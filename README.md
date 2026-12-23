<p align="center">
  <img src="app/src-tauri/icons/app-icon-dark-mac.png" alt="Numlex app icon" width="128" height="128"/>
</p>

<h1 align="center">Numlex</h1>

<p align="center">
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/Rust-workspace-orange?style=flat-square&amp;logo=rust&amp;logoColor=white" alt="Rust"/></a>
  <a href="https://v2.tauri.app"><img src="https://img.shields.io/badge/Tauri-2.x-24C8DB?style=flat-square&amp;logo=tauri&amp;logoColor=white" alt="Tauri 2"/></a>
  <a href="https://github.com/Qulierm/Numlex/releases/latest"><img src="https://img.shields.io/github/v/release/Qulierm/Numlex?style=flat-square&amp;logo=github&amp;label=Release" alt="Latest release"/></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-blue?style=flat-square" alt="MIT License"/></a>
  <a href="https://github.com/Qulierm/homebrew-tap"><img src="https://img.shields.io/badge/Homebrew-Numlex-FFCC00?style=flat-square&amp;logo=homebrew&amp;logoColor=black" alt="Install Numlex with Homebrew"/></a>
  <a href="https://www.producthunt.com/products/numlex"><img src="https://img.shields.io/badge/Product%20Hunt-Numlex-DA552F?style=flat-square&amp;logo=producthunt&amp;logoColor=white" alt="Numlex on Product Hunt"/></a>
  <a href="https://alternativeto.net/software/numlex/about/"><img src="https://img.shields.io/badge/AlternativeTo-Numlex-0081C6?style=flat-square&amp;logo=alternativeto&amp;logoColor=white" alt="Numlex on AlternativeTo"/></a>
</p>

<p align="center">
  A notepad calculator: type plain lines, get live, checked results — natural math,
  variables, percentages, dates, unit and currency conversions, and reusable
  live answer tokens.
</p>

<p align="center">
  <a href="https://github.com/Qulierm/Numlex/releases/latest">Download the latest release</a>
</p>

<p align="center">
  <a href="Assets/NumlexScreenshot.webp">
    <img src="Assets/NumlexScreenshot.webp" alt="Numlex Desktop: a sheet with variables, conversions, percentages, currencies and dates, its answers and their sum, and the list of sheets and folders" width="900"/>
  </a>
</p>

## Features

<table>
  <tr>
    <th>Variables &amp; Functions</th>
    <th>Natural Calculations</th>
  </tr>
  <tr>
    <td align="center"><a href="https://github.com/Qulierm/Numlex/blob/swift-5/Assets/Demos/base.gif"><img src="https://raw.githubusercontent.com/Qulierm/Numlex/swift-5/Assets/Demos/base.gif" alt="Typing a variable assignment, a percentage of that variable, a power and a trigonometric function, with live results and a live total" width="388"/></a></td>
    <td align="center"><a href="https://github.com/Qulierm/Numlex/blob/swift-5/Assets/Demos/household.gif"><img src="https://raw.githubusercontent.com/Qulierm/Numlex/swift-5/Assets/Demos/household.gif" alt="A household section with arithmetic, a percentage, a section total and a date calculation, each with a live result" width="388"/></a></td>
  </tr>
  <tr>
    <td align="center"><em>Name values, apply functions, and totals stay live</em></td>
    <td align="center"><em>Arithmetic, percentages, section totals and dates — as plain lines</em></td>
  </tr>
  <tr>
    <th>Units &amp; Currencies</th>
    <th>Linked Answers</th>
  </tr>
  <tr>
    <td align="center"><a href="https://github.com/Qulierm/Numlex/blob/swift-5/Assets/Demos/kilometres.gif"><img src="https://raw.githubusercontent.com/Qulierm/Numlex/swift-5/Assets/Demos/kilometres.gif" alt="Distance, temperature, currency and mass conversions with live results" width="388"/></a></td>
    <td align="center"><a href="https://github.com/Qulierm/Numlex/blob/swift-5/Assets/Demos/linked.gif"><img src="https://raw.githubusercontent.com/Qulierm/Numlex/swift-5/Assets/Demos/linked.gif" alt="Answer bubbles reusing earlier results as they are typed into later lines" width="388"/></a></td>
  </tr>
  <tr>
    <td align="center"><em>Convert distance, temperature, mass and currency in one line</em></td>
    <td align="center"><em>Reuse any result as a bubble that stays in sync</em></td>
  </tr>
</table>

Numlex is an offline-first notebook calculator built in Rust &amp; Tauri for
Windows, Linux and macOS. Enter ordinary text lines for arithmetic, named
values, percentages, functions, dates, time zones, finance, weather, money,
unit conversions, totals and more. Results update as you edit; reusable answer
tokens stay linked to their source. The engine uses explicit typed rules rather
than silently guessing at invalid input.

The previous native macOS Swift **5.0.1** codebase is preserved on the
[`swift-5`](https://github.com/Qulierm/Numlex/tree/swift-5) branch (and tag
[`5.0.1`](https://github.com/Qulierm/Numlex/releases/tag/5.0.1)) and remains
the behavioral reference for answers.

## User documentation

The user manuals live on the [Numlex documentation site](https://www.numlex.tech/docs/):

- [Linked answers](https://www.numlex.tech/docs/linked-answers/)
- [Sheets and files](https://www.numlex.tech/docs/sheets-files/)
- [Styling and constants](https://www.numlex.tech/docs/styling-constants/)

Published manuals describe released behavior and may lag `main`; source code
and tests define the behavior of the current branch.

## Download and install

The current published [latest release](https://github.com/Qulierm/Numlex/releases/latest)
is the native macOS Swift **5.0.1** build (macOS 26 or later on Apple silicon).
Open the disk image and drag **Numlex.app** into Applications.

Numlex is ad-hoc signed and not notarized, so macOS may show a first-launch
warning. If you downloaded it from the official release, use Finder's normal
Control-click (or right-click) → **Open** confirmation; do not disable
Gatekeeper.

You can also install the macOS release from the project's custom Homebrew tap:

```sh
brew install --cask Qulierm/tap/numlex
```

This is the [Numlex tap](https://github.com/Qulierm/homebrew-tap), not the
Homebrew core cask. The same signing and first-launch guidance applies.

For the Rust &amp; Tauri desktop app on `main`:

- **Windows**: portable `numlex-desktop.exe` and an NSIS installer are built by the [Build Windows](https://github.com/Qulierm/Numlex/actions/workflows/build-windows.yml) workflow.
- **macOS**: builds locally as an unsigned app bundle and DMG.
- **Linux**: packages are built by the workflows in `.github/workflows`, but have not been tried yet.

## Build and test

Prerequisites: Rust, Node.js and the [Tauri prerequisites](https://tauri.app/start/prerequisites/).

```sh
cd app
npm install
npm run tauri dev           # run desktop app in development
npm run tauri build         # build production bundle

cargo test --workspace
cd app && npx tsc --noEmit && npm test
```

Use `--data-dir <dir>` or `NUMLEX_DATA_DIR` to keep test runs separate from your own sheets.

You can also run the UI in a browser backed by the same Rust engine:

```sh
cargo run -p numlex-shell --example serve /tmp/numlex-sheets
npm --prefix app run dev
```

Update checks read a JSON manifest from `https://numlex.tech/desktop/latest.json`
(override with `NUMLEX_UPDATE_URL`). After a click the app downloads the package
from the GitHub release, checks its signature, replaces itself and restarts. The
portable Windows program cannot do that and opens the release page instead.

See [AGENTS.md](AGENTS.md) for architecture and contributor conventions.

<details>
<summary>Architecture, golden recordings &amp; intentional differences from Swift 5.0.1</summary>

### Architecture

Dependencies flow one way: `numlex-core` ← `numlex-shell` ← `app/src-tauri`.

- `crates/numlex-core` — pure calculation engine (text in, typed answers out).
- `crates/numlex-shell` — saved sheets, exchange rates, lookup caches and JSON request worker.
- `crates/numlex-wasm` — the engine as WebAssembly, for the Obsidian plugin in `obsidian`.
- `app` — TypeScript + CodeMirror 6 UI (no framework). `app/src-tauri` is the thin Tauri 2 shell.
- `resources` — offline catalogs copied unchanged from Numlex 5.0.1 and verified by SHA-256 checksums.
- `tools/golden` — Swift and Python tools for recording golden answers from Numlex 5.0.1.
- `tools/units.py` — generates the unit tables from the Swift catalog.

### Obsidian plugin (prototype)

`obsidian` holds a plugin that answers ` ```numlex ` blocks in notes, both
rendered and while they are typed. It runs the same engine, built from
`crates/numlex-wasm` as WebAssembly, and takes its settings from `app/src`.
Once a note shows such a block, it downloads exchange rates from
`open.er-api.com` every hour and keeps the last ones on the device for use offline.

```sh
brew install rustup
"$(brew --prefix rustup)/bin/rustup" toolchain install 1.95.0 --profile minimal --target wasm32-wasip1
npm --prefix obsidian install
npm --prefix obsidian run engine
npm --prefix obsidian run build
npm --prefix obsidian test
npm --prefix obsidian run compare
```

`compare` checks that both builds of the engine give the same answers to the
golden recordings.

The app carries the built plugin inside and puts it into a vault from
Settings → Obsidian; turning it on stays with the user, in Obsidian. An app built
before the plugin has none, and the section says so. By hand, copy `main.js`,
`manifest.json` and `styles.css` from `obsidian/dist` to
`.obsidian/plugins/numlex` of a vault.

### Golden recordings

`tests/golden.rs` replays answers recorded from Numlex 5.0.1. The repository holds samples. To check full recordings, check out tag `5.0.1` of the Swift app, apply `tools/golden/engine.patch` and add the Swift files of `tools/golden` as an executable target `Golden` that depends on `NumlexCore`. Then:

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

Temporal answers have their own recording, `tests/golden/temporal.tsv`, made with `tools/golden/temporal.py` and `tools/golden/temporal.swift` (in an executable target `TemporalGolden`):

```sh
python3 tools/golden/temporal.py > tools/golden/temporal_corpus.tsv
swift run TemporalGolden tools/golden/temporal_corpus.tsv > golden/temporal.tsv
```

`tools/golden/sheets.py 17 stress` makes a larger seed-17 sheet corpus for longer checks. `tools/golden/links.py 1 40000 lines.txt` mixes the random lines with totals, tags and links.

### Intentional differences from Swift 5.0.1

- A percent phrase where a digit follows a link directly crashes Swift. Here it is an invalid reference.
- With a space as the thousands separator, Swift reads `5 km + 300 m` as `300000005`. Here it is `5.3 km`.
- With regional separators, Swift does not color numbers.
- Swift copies negative money as `$-5.00`. Here it is `-$5.00`.
- A sheet without a name of its own is named after its first line with text. Swift takes the first line it can calculate, so sheets that start with a heading or a note stay `Sheet 5`.
- Extra desktop-only features: a black theme, custom folder icons, saved color presets, installing the Obsidian plugin from the settings, and an in-app sidebar menu button on Windows/Linux instead of a legacy Win32 menu bar.

One platform limitation: `chrono-tz` stops its DST tables after 2099, while Foundation keeps applying the last rule. Timezone results through 2099 match; far-future summer timestamps can differ by an hour.

</details>

## License

Numlex is available under the [MIT License](LICENSE).
