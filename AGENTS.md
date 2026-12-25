# AGENTS.md: working in this repository

For coding agents and for anyone who changes this code. [README.md](README.md)
describes the product, the golden recordings and the intended differences from
Swift.

Numlex Desktop is the Rust version of the Numlex notepad calculator for
Windows, Linux and macOS. The native macOS app (`../numlex`, Swift) stays a
separate product. Its release **5.0.1** is the reference for answers, layout,
behavior and colors.

## Before you change anything

- Read the source and the tests of the part you change. When a document and the
  code disagree, the code is right; fix the document in the same change.
- Run `git status --short` and look at the recent history. Other sessions work
  here too. Keep every edit, commit, branch and worktree you did not make.
- Look up how Swift 5.0.1 behaves before you decide how something should behave:
  `git -C ../numlex show 5.0.1:Sources/NumlexCore/Engine/Evaluator.swift`.
  The working tree there can hold unreleased edits, so read the tag.
- Do not change `../numlex`, the website or the Homebrew tap unless the task
  says so.

## Map

| Path | What it is | Must not know |
| --- | --- | --- |
| `crates/numlex-core` | The engine: text in, typed answers out | files of the user (except the two lookup caches), settings, windows |
| `crates/numlex-shell` | Saved sheets, rates, lookups, the JSON requests of the window | Tauri |
| `crates/numlex-wasm` | The engine as WebAssembly, for the plugin | the network, files |
| `obsidian` | The Obsidian plugin: `blocks.ts` finds blocks, `engine.ts` runs the engine, `rates.ts` keeps exchange rates fresh, `editing.ts` and `draw.ts` show answers | how answers are calculated |
| `app/src` | The window: TypeScript, CodeMirror 6, no framework | how answers are calculated |
| `app/src-tauri` | Windows, menu, tray, shortcuts, file dialogs, updates | sheets and answers |
| `resources` | Offline catalogs, unchanged from Swift 5.0.1 | |
| `tools` | Python and Swift tools that record answers and generate tables | |

Dependencies go one way: `numlex-core` ← `numlex-shell` ← `app/src-tauri`. The
window reaches the shell only through `app/src/backend.ts`.

### Engine (`crates/numlex-core/src`)

- `sheet.rs` evaluates a whole sheet from top to bottom; `line.rs` one line.
- `line.rs` tries **lanes** in a fixed order, and the first one that recognizes
  the line owns its answer. The order is behavior: a new lane in the wrong place
  takes lines from others. Lanes include `weather`, `geo`, `math_phrases`,
  `money`, `dates`, `logic`, `integer`, `phrases`, `mixed`, `convert`,
  `percent`, `financial/` and `temporal/`.
- `normalize.rs` → `tokenizer.rs` → `parser.rs` handle plain arithmetic.
- `reference.rs` evaluates links to other lines, `aggregate.rs` totals and tags.
- `names.rs` holds variables and constants, `units/` units and quantities.
- `display.rs`, `format.rs`, `presentation.rs` and `pattern.rs` turn answers into
  text. `highlight.rs` colors the editor, `typing.rs` rewrites a line while it is
  typed, `paste.rs` converts pasted numbers.
- `budget.rs` refuses lines that are too long or nested too deeply.

### Shell (`crates/numlex-shell/src`)

- `lib.rs`: the `Request` enum and one worker thread that owns the store. All
  windows go through it, so requests never overlap.
- `store.rs`: the library, its file, recovery and the import from the macOS app.
- `environment.rs`: settings from the window become an engine `Context`.
- `view.rs`: a sheet as the window draws it: rows, colors, links, total.

### Window (`app/src`)

- `main.ts`: state, saving, syncing between windows, commands, shortcuts.
- `editor.ts`: the CodeMirror editor and the answers beside it.
- `identity.ts`: line IDs and links while the text changes.
- `shared.ts`: what a window changed, and how it takes over others' changes.
- `sidebar.ts`, `menu.ts`, `preferences.ts`, `printing.ts`, `quick.ts`: the parts
  their names say.
- `shortcuts.ts`: the key of a shortcut on any layout; `printed.ts`: a line on paper.
- `updates.ts`: the dialog that offers, downloads and installs a new version.
- `welcome.ts`: the animation of the first launch, all of it driven by one clock.
- `settings.ts`: every setting with its default and check.
- `dom.ts` (`el`, `icon`), `motion.ts`, `strings.ts`, `style.css`: shared tools.

## Rules that must hold

### Answers

- Answers stay typed (`Answer`, `Value`, `Quantity`). Never evaluate by comparing
  or replacing displayed text, and never guess: a lane that does not understand
  a line leaves it alone.
- Rounding and notation change only what is shown. Stored values, links and
  totals keep full precision.
- The engine does not read the clock, the locale or the network by itself during
  evaluation. They arrive in `Context`, so the same input gives the same answer.
- Long, deeply nested or strange input must not crash or hang. Take care with
  indexing and slicing: `str` offsets are bytes, link and color offsets are
  **UTF-16 units**, and the text can hold emoji and the link marker.
- Match Swift 5.0.1, quirks included, unless README lists the difference. A new
  intended difference goes into that list, and the reason into a comment.

### Lines and links

- One logical line per `\n`, empty lines included. `lineIds` has exactly one
  unique ID per line, and an ID follows its line through edits.
- A link is a U+FFFC marker in the text (one UTF-16 unit) and an entry in `links`
  with the ID of its source line. It shows the source's current answer, never a
  stored number, and only lines above it can be a source.
- `content`, `lineIds` and `links` are always changed and saved together.
- Highlights and answer formats belong to line IDs, not to line numbers.

### Saving and several windows

- A window sends only what it changed (`changesSince` in `shared.ts`,
  `Changes` and `Library::apply` in `store.rs`). **Never send or store the whole
  library from a window**: it wipes what other windows did.
- `Request::Edit` writes the text only when `modifiedAt` is set. Without it the
  request only answers.
- Everything that reads or writes the store in `main.ts` goes through `inOrder`.
- After a change Rust calls `__numlexChanged` in the other windows and they
  `merge`. A new request that changes the library belongs in
  `Request::changes_library`.
- `store.json` is replaced in one step. A damaged file is copied to
  `store-backup-<time>.json` first; one that can be neither read nor copied is
  never overwritten.
- New fields of saved data need `#[serde(default)]`, so old files still open. Do
  not raise `VERSION` without a migration.

### Windows of the app

- Every sheet window is built from the entry in `tauri.conf.json`, so they all
  look alike. `quick` is a hidden window that exists all the time and is not a
  sheet window; use `sheet_windows` to leave it out. It is transparent, so it has
  no native shadow on Windows: that one brings a white frame.
- The app must stay usable with no window open: menu, tray and Dock open one.
- A new window label or plugin command also needs `capabilities/default.json`.
- Only one process may use the normal data directory; a second start shows the
  first one's window. Runs with `--data-dir` or `NUMLEX_DATA_DIR` are not limited,
  so give each its own directory.

### Resources and generated files

- `resources/*` have SHA-256 sums in `sources.json`, checked when they load. A
  wrong sum makes the catalog unavailable. Do not edit these files or their
  sums by hand; copy both unchanged from a Swift release.
- `units/data.rs` and `units/currencies.rs` come from `tools/units.py`:
  `python3 tools/units.py <dir of the Swift unit files> crates/numlex-core/src/units`.
- `tests/golden/*.tsv` are recorded from Swift. Never edit a row to make a test
  pass. Fix the engine, or record again as README describes.

### Network, privacy and safety

- The app contacts only exchange rates (`open.er-api.com`), weather and places
  (`*.open-meteo.com`), the update manifest (`numlex.tech`) and, after a click on
  "Update", the package from the GitHub release. The first three are fetched by the
  window and listed in the CSP of `tauri.conf.json`; the others by Rust. A new
  address needs a good reason and the user's agreement.
- Send nothing but the query itself. No telemetry or analytics.
- Without a connection everything else keeps working, with cached data.
- The Obsidian plugin goes only into vaults that Obsidian itself lists; the page names
  one by its ID. Never turn the plugin on for the user or touch its `data.json`.
- `open_url` opens only `https://`. Do not add commands that let the page read,
  write or run anything it names itself; files go through the system dialogs.
- Put user text into the page with `textContent` or `el(...)`, not `innerHTML`.

## Design

- Keep the layout of the macOS app: sheet list, editor, answer column. Ask before
  changing the layout, the way of working or the colors.
- Colors are those of `Design.swift` in 5.0.1 and live as variables at the top of
  `style.css`, for light and dark. The black theme is our own and changes only some of
  the dark ones. Use the variables, not new color values.
- Controls are strict and flat, after headlessui.com: translucent fills, thin
  lines, system font. No raised or 3D buttons, gradients on controls, glows or
  decorative icons. Raised buttons were rejected as cartoonish.
- Secondary text stays readable; do not make it paler or smaller.
- Movement is short and goes through `motion.ts` or CSS that respects
  `prefers-reduced-motion`.
- Write `backdrop-filter` without its `-webkit-` form. The build adds that one, and
  drops the standard one when both are there, which leaves Windows without blur.
- Texts must not name macOS, its keys or its menu bar on other systems (`isMac`).
- Everything works from the keyboard and has a name for screen readers.
- Check all three themes, a narrow window (720 px) and long texts such as German.

## Code style

- Short names in plain English, small functions, few comments. A comment says why
  something is so, or what a type is for, not what the next line does. Doc
  comments are full sentences.
- Code, comments, README and commits are in English.
- Match the file you are in. **Do not run `cargo fmt` over the project**: the code
  is not formatted with it, and the diff would bury your change.
- Fix new Clippy warnings in code you touch. Older ones are still there; leave
  them out of unrelated changes.
- TypeScript is strict, imports carry `.ts`, and types use `import type`. No enums
  or parameter properties: Node runs the tests without compiling them.
- The page has to work in Safari 15.4 (macOS 12.3+) and Chrome 105 web views.
- Add a dependency only when it saves real work. `package.json` pins the exact
  versions of what the page uses. `Cargo.lock` and `package-lock.json` change
  only together with a dependency.

## Common changes

**A setting.** Add its default in `settings.ts` (choices and limits too), the
control in `preferences.ts` and its texts in all six languages. If answers
depend on it, pass it in `environment()`, add it to `Environment` in `backend.ts`
and `environment.rs`, with a default there. Update the settings test.

**A text.** Add the key to all of `en`, `ru`, `de`, `fr`, `it` and `zh` in
`strings.json` with the same `{placeholders}`; a test compares them. Take the
translation from the Swift app when it has the text. Menu texts also go through
`menuLabels()` in `main.ts`, with an English default in `build_menu`.

**A command.** Add the menu item in `build_menu`, its label in `menuLabels()`, its
case in `__numlexMenu` and, if it has one, the shortcut in the `keydown` handler.
Use Command on macOS and Ctrl elsewhere.

**A request.** Add it to `Request` and `Worker::answer`, a typed function in
`backend.ts` and a test in the crate. JSON is camelCase. It then works in the app
and in the browser.

**Engine behavior.** Look up Swift, write the failing test, then change the one
lane that owns the line. Check that lanes after it still get their lines, and
that links (`reference.rs`), coloring (`highlight.rs`) and typing (`typing.rs`)
agree.

**A finished feature.** Update the table in README.

## Run

```sh
cd app && npm install
npx tauri dev -- -- --data-dir /tmp/numlex-test
```

In a browser, with the same engine, in two terminals:

```sh
cargo run --release -p numlex-shell --example serve /tmp/numlex-test
npm --prefix app run dev
```

It opens at `http://localhost:1420`, and the engine listens on port 1421. The
browser has no menu, tray, Quick Calculator shortcut or file dialogs, so check
those in the app:

```sh
cd app && npx tauri build --debug --bundles app
open -n "../target/debug/bundle/macos/Numlex Desktop.app" --args --data-dir /tmp/numlex-test
```

| Variable | Use |
| --- | --- |
| `NUMLEX_DATA_DIR` | Data directory, like `--data-dir` |
| `NUMLEX_MACOS_STORE` | A `store.json` to import instead of the macOS app's own |
| `NUMLEX_UPDATE_URL` | Another HTTPS update manifest; debug builds also take `http://127.0.0.1:…` |
| `NUMLEX_OBSIDIAN_LIST` | An `obsidian.json` with test vaults instead of the user's own |
| `NUMLEX_REQUIRE_PLUGIN` | Fails the build of the app when the Obsidian plugin was not built before it |
| `NUMLEX_GOLDEN` | Directory with full recordings for `cargo test` |
| `NUMLEX_SHOW` | How many golden differences to print |

**Always test with a data directory of your own.** To test with real sheets, copy
them there first. The directory does not cover everything: window positions
(`.window-state.json` in the config folder of the app) and the last Quick
Calculator input (local storage) are shared with the normal app. The global
shortcut is taken from it as well while a test copy runs. Stop only the copies
you started, by process ID.

## Checks

Run all of these before a commit; they are independent and can run at the same
time:

```sh
cargo test --workspace
cd app && npx tsc --noEmit && npm test
cargo clippy --workspace --all-targets
git diff --check
```

- A bug fix comes with a test that fails without it. Rust unit tests stand in the
  file they test, engine tests in `crates/numlex-core/tests`, window logic in
  `app/test`. Keep logic that needs a test out of `main.ts`, which cannot be
  loaded without a page.
- `cargo test` replays samples of the recordings. After larger engine changes run
  the full recordings with `--release` and compare with the state before your
  change: a recording from an older engine patch can differ already.
- For changes in the window, look at the result in the app or the browser. For
  saving, try two windows. For windows, close them all and open one again.
- Report what you did not check. Linux builds have never been run and Windows ones only
  briefly, so do not claim that something works there.

## Commits and releases

- One topic per commit, with a short English summary in the imperative and the
  reason in the body when it is not obvious.
- Stage files by name, never `git add .` or `git add -A`. Do not commit `target`,
  `node_modules`, `dist`, `app/src-tauri/gen` or anyone's sheets.
- Do not rewrite history, force-push, reset, clean or stash away work.
- These need an explicit request each time: pushing, a remote repository or pull
  request, a version change, tags, installers for others, signing, the update
  manifest and anything on the website.
- The version is in `Cargo.toml` (`workspace.package`) and `app/package.json`;
  change both. The update check compares the one from `Cargo.toml`.
- Updates install only packages signed for exactly their version. The public key is
  in `tauri.conf.json`; the private one is a secret of the GitHub repository and
  only `sign-release.yml` uses it. Without it installed copies never update again.
- The app embeds `obsidian/dist`. Before a release build on your own Mac, build the
  engine and the plugin again and set `NUMLEX_REQUIRE_PLUGIN=1`; GitHub does both.
- A release ends with `latest.json` among its files. It goes to the website last,
  unchanged, as `public/desktop/latest.json`. When GitHub had no Mac, upload
  `Numlex-<version>-macOS-arm64.dmg`, `Numlex.dmg`,
  `Numlex-<version>-macOS-arm64.app.tar.gz`,
  `Numlex-<version>-macOS-x64.dmg` and
  `Numlex-<version>-macOS-x64.app.tar.gz` by hand and run "Sign release".
- Never read, print or commit private keys or certificates.
