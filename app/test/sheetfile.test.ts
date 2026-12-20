import assert from "node:assert/strict";
import { test } from "node:test";
import type { Sheet } from "../src/backend.ts";
import { exportSheet, parseSheetFile, suggestedFilename } from "../src/sheetfile.ts";

const sheet: Sheet = {
  id: "sheet",
  title: "Budget",
  isTitleCustom: true,
  content: "5\n\uFFFC + 1\n",
  lineIds: ["11111111-1111-4111-8111-111111111111", "22222222-2222-4222-8222-222222222222", "33333333-3333-4333-8333-333333333333"],
  links: [{ source: "11111111-1111-4111-8111-111111111111", labelLine: 1, location: 2 }],
  folder: null,
  createdAt: 1,
  modifiedAt: 1,
  highlights: [{ lineId: "22222222-2222-4222-8222-222222222222", color: "green" }],
  answerDisplay: [{ lineId: "11111111-1111-4111-8111-111111111111", decimalPlaces: 4, notation: "scientific" }],
};

test("a sheet exports and imports with its text, links and display settings", () => {
  const imported = parseSheetFile(exportSheet(sheet));
  assert.ok(imported);
  assert.equal(imported.title, "Budget");
  assert.equal(imported.content, sheet.content);
  assert.equal(imported.isTitleCustom, true);
  assert.deepEqual(imported.lineIds, sheet.lineIds);
  assert.deepEqual(imported.links, sheet.links);
  assert.deepEqual(imported.highlights, sheet.highlights);
  assert.deepEqual(imported.answerDisplay, sheet.answerDisplay);
});

test("damaged metadata costs only itself, damaged text is rejected", () => {
  assert.equal(parseSheetFile("not json"), null);
  assert.equal(parseSheetFile('{"title":"x"}'), null);
  const imported = parseSheetFile(JSON.stringify({
    title: "Sheet 2",
    content: "a\n\uFFFC",
    lineIDs: ["bad", "11111111-1111-4111-8111-111111111111"],
    references: [
      { sourceLineID: "11111111-1111-4111-8111-111111111111", labelLine: 1, location: 2 },
      { sourceLineID: "11111111-1111-4111-8111-111111111111", labelLine: 1, location: 0 },
    ],
    highlights: [{ lineID: "22222222-2222-4222-8222-222222222222", color: "pink" }, { lineID: "x", color: "green" }],
    answerDisplay: [{ lineID: "22222222-2222-4222-8222-222222222222", decimalPlaces: 99, notation: "nope" }],
  }));
  assert.ok(imported);
  assert.equal(imported.isTitleCustom, false);
  assert.deepEqual(imported.links.map((link) => link.location), [2]);
  assert.deepEqual(imported.highlights, []);
  assert.deepEqual(imported.answerDisplay, []);
});

test("suggested file names are Finder safe", () => {
  assert.equal(suggestedFilename("My / Sheet"), "My - Sheet.nlx");
  assert.equal(suggestedFilename("../secret"), "-.-secret.nlx");
  assert.equal(suggestedFilename(""), "Sheet.nlx");
  assert.equal(suggestedFilename("x.nlx"), "x.nlx");
});
