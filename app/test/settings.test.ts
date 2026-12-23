import assert from "node:assert/strict";
import { test } from "node:test";
import { defaultSettings, readSettings, themeOf } from "../src/settings.ts";
import tables from "../src/strings.json" with { type: "json" };

test("missing and unusable settings get their defaults", () => {
  assert.deepEqual(readSettings(null), defaultSettings);
  const settings = readSettings({
    fontSize: 900,
    decimalPlaces: "two",
    region: "moon",
    notation: "fraction",
    maxDenominator: 7,
    sidebar: false,
    colors: { numbers: "#ff0000", units: "red", unknown: "green" },
    constants: [{ name: "rent", value: "900" }, { name: "", value: "" }, null, { name: 5 }],
    units: "rope",
  });
  assert.deepEqual(settings, {
    ...defaultSettings,
    fontSize: 32,
    notation: "fraction",
    sidebar: false,
    colors: { numbers: "#ff0000" },
    constants: [{ name: "rent", value: "900" }],
  });
});

test("only the automatic theme follows the system", () => {
  assert.deepEqual([themeOf("auto", false), themeOf("auto", true)], ["light", "dark"]);
  assert.deepEqual([themeOf("light", true), themeOf("dark", false)], ["light", "dark"]);
  assert.equal(themeOf("black", false), "black");
  assert.equal(readSettings({ appearance: "black" }).appearance, "black");
});

test("settings come back as they were saved", () => {
  const changed = {
    ...defaultSettings,
    surface: "sand",
    colors: { labels: "green" },
    colorPresets: [{ id: "p1", name: "Warm", surface: "sand" as const, colors: { numbers: "#ff8800" } }],
    pattern: "0.0",
  };
  assert.deepEqual(readSettings(JSON.parse(JSON.stringify(changed))), changed);
});

test("invalid color presets are cleaned or dropped", () => {
  const settings = readSettings({
    colorPresets: [
      { id: "ok", name: "  Ocean  ", surface: "slate", colors: { numbers: "#00aaff", units: "nope" } },
      { id: "bad-surface", name: "Fallback", surface: "mars", colors: { comments: "blue" } },
      { id: "empty", name: "   ", surface: "neutral", colors: {} },
      null,
    ],
  });
  assert.deepEqual(settings.colorPresets, [
    { id: "ok", name: "Ocean", surface: "slate", colors: { numbers: "#00aaff" } },
    { id: "bad-surface", name: "Fallback", surface: "neutral", colors: { comments: "blue" } },
  ]);
});

test("every language has every text", () => {
  const keys = Object.keys(tables.en).sort();
  for (const [language, table] of Object.entries(tables)) {
    assert.deepEqual(Object.keys(table).sort(), keys, language);
    const placeholders = (text: unknown) => String(text).match(/\{\w+\}/g) ?? [];
    for (const key of keys.filter((key) => key !== "lines")) {
      const [own, english] = [table, tables.en].map((t) => placeholders((t as Record<string, unknown>)[key]));
      assert.deepEqual(own, english, `${language}: ${key}`);
    }
  }
});
