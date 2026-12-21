import assert from "node:assert/strict";
import { test } from "node:test";
import type { Library, Sheet } from "../src/backend.ts";
import { type Changes, changesSince, merge } from "../src/shared.ts";

const sheet = (id: string, content = "1"): Sheet => ({
  id, title: id, isTitleCustom: false, content, lineIds: [`${id}1`], links: [],
  folder: null, createdAt: 0, modifiedAt: 0, highlights: [], answerDisplay: [],
});

const start = (): Library => ({
  version: 1,
  sheets: [sheet("a"), sheet("b")],
  folders: [{ id: "f", title: "Folder" }],
  selected: "a",
  settings: { sort: "edited", fontSize: 20 },
});

/** What the store does with the changes of a window. */
function store(library: Library, changes: Changes | undefined) {
  if (!changes) return;
  library.sheets = library.sheets.filter(({ id }) => !changes.removed.includes(id));
  library.sheets.push(...structuredClone(changes.added));
  for (const change of changes.changed) {
    Object.assign(library.sheets.find(({ id }) => id === change.id) ?? {}, structuredClone(change));
  }
  library.settings = { ...(library.settings as object), ...changes.settings };
}

test("nothing changed, nothing saved", () => {
  assert.equal(changesSince(start(), start()), undefined);
});

test("an old window does not undo what another one did", () => {
  const saved = start();
  const old = start();
  const other = start();
  other.sheets.push(sheet("c"));
  other.sheets[1]!.content = "2";
  other.settings = { sort: "name", fontSize: 20 };
  store(saved, changesSince(start(), other));

  old.selected = "b";
  old.sheets[1]!.highlights = [{ lineId: "b1", color: "green" }];
  store(saved, changesSince(start(), old));

  assert.deepEqual(saved.sheets.map(({ id }) => id), ["a", "b", "c"]);
  assert.equal(saved.sheets[1]!.content, "2");
  assert.equal(saved.sheets[1]!.highlights!.length, 1);
  assert.deepEqual(saved.settings, { sort: "name", fontSize: 20 });
});

test("only the changed fields are saved", () => {
  const own = start();
  own.sheets[0]!.folder = "f";
  own.sheets.splice(1, 1);
  const changes = changesSince(start(), own)!;
  assert.deepEqual(changes.changed, [{ id: "a", folder: "f" }]);
  assert.deepEqual(changes.removed, ["b"]);
  assert.deepEqual(changes.added, []);
  assert.deepEqual(changes.settings, {});
});

test("a window takes over changes and keeps its own unsaved ones", () => {
  const own = start();
  const [a, b] = own.sheets;
  a!.content = "typing";
  own.sheets.push(sheet("new"));
  own.settings = { sort: "edited", fontSize: 30 };
  const fresh = start();
  fresh.sheets[0]!.content = "theirs";
  fresh.sheets[0]!.folder = "f";
  fresh.sheets[1]!.content = "theirs";
  fresh.sheets.push(sheet("c"));
  fresh.folders[0]!.title = "Renamed";
  fresh.settings = { sort: "name", fontSize: 20 };
  merge(start(), own, fresh);

  assert.deepEqual(own.sheets.map(({ id }) => id), ["a", "b", "c", "new"]);
  assert.equal(own.sheets[0], a);
  assert.deepEqual([a!.content, a!.folder, b!.content], ["typing", "f", "theirs"]);
  assert.equal(own.folders[0]!.title, "Renamed");
  assert.deepEqual(own.settings, { sort: "name", fontSize: 30 });
});

test("deleted sheets stay deleted", () => {
  const own = start();
  own.sheets.splice(0, 1);
  const fresh = start();
  fresh.sheets.splice(1, 1);
  merge(start(), own, fresh);
  assert.deepEqual(own.sheets, []);
});

test("folder icons sync and keep unsaved local choices", () => {
  const own = start();
  own.folders[0]!.icon = "wallet";
  const changes = changesSince(start(), own)!;
  assert.equal(changes.folders.length, 1);
  assert.equal(changes.folders[0]!.icon, "wallet");

  const fresh = start();
  fresh.folders[0]!.title = "Budget";
  fresh.folders[0]!.icon = "chart";
  merge(start(), own, fresh);
  assert.equal(own.folders[0]!.title, "Budget");
  assert.equal(own.folders[0]!.icon, "wallet");

  const clean = start();
  merge(start(), clean, fresh);
  assert.equal(clean.folders[0]!.icon, "chart");
});
