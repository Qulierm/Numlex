import assert from "node:assert/strict";
import { test } from "node:test";
import { shortcutKey } from "../src/shortcuts.ts";

test("shortcuts work on a Russian layout", () => {
  assert.equal(shortcutKey({ key: "т", code: "KeyN" }), "n");
  assert.equal(shortcutKey({ key: "Ь", code: "KeyM" }), "m");
  assert.equal(shortcutKey({ key: "б", code: "Comma" }), ",");
  assert.equal(shortcutKey({ key: "\\", code: "Backslash" }), "\\");
});

test("Latin layouts keep their own letters", () => {
  assert.equal(shortcutKey({ key: "N", code: "KeyN" }), "n");
  // Dvorak has its N where a US keyboard has L.
  assert.equal(shortcutKey({ key: "n", code: "KeyL" }), "n");
  assert.equal(shortcutKey({ key: "ö", code: "Semicolon" }), "ö");
});
