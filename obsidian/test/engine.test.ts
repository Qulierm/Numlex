import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { test } from "node:test";
import { environment, readSettings } from "../../app/src/settings.ts";
import { Engine } from "../src/engine.ts";

const file = new URL("../dist/engine.wasm", import.meta.url);
const skip = existsSync(file) ? false : "build the engine first: npm run engine";
const settings = environment(readSettings({ region: "standard" }));
const shown = (engine: Engine, content: string) =>
  engine.answer("note#0", content, settings).rows.map((row) => row.text ?? null);

test("answers a block", { skip }, async () => {
  const engine = await Engine.load(readFileSync(file));
  assert.deepEqual(
    shown(engine, "# Trip\nrent = $1,200\nrent + 10%\n5 km to m\n\nА это текст 🙂"),
    [null, "$1,200.00", "$1,320.00", "5,000 m", null, null],
  );
});

test("converts with the rates it was given, also after an error", { skip }, async () => {
  const engine = await Engine.load(readFileSync(file));
  const rates = (EUR: number) => ({ result: "success", base_code: "USD", rates: { USD: 1, EUR } });
  assert.equal(engine.answer("note#0", "100 USD to EUR", settings).rows[0]?.note?.kind, "ratesUnavailable");
  assert.equal(engine.useRates(rates(0.5)), true);
  assert.equal(engine.useRates(rates(0)), false);
  assert.deepEqual(shown(engine, "100 USD to EUR"), ["€50.00"]);
  const { encode } = TextEncoder.prototype;
  TextEncoder.prototype.encode = () => {
    TextEncoder.prototype.encode = encode;
    throw new Error("stopped");
  };
  assert.throws(() => shown(engine, "1"), /stopped/);
  assert.deepEqual(shown(engine, "100 USD to EUR"), ["€50.00"]);
});

test("keeps a random number", { skip }, async () => {
  const engine = await Engine.load(readFileSync(file));
  const [first] = shown(engine, "random number between 1 and 1000000");
  assert.ok(first);
  assert.deepEqual(shown(engine, "random number between 1 and 1000000"), [first]);
});

test("survives deep, long and broken input", { skip }, async () => {
  const engine = await Engine.load(readFileSync(file));
  const deep = [`${"(".repeat(128)}1${")".repeat(128)}`, `${"2^".repeat(127)}1`, `${"-".repeat(128)}1`];
  assert.equal(shown(engine, deep.join("\n")).length, 3);
  assert.equal(shown(engine, Array(2000).fill("1 + 2").join("\n")).at(-1), "3");
  assert.throws(() => engine.answer("note#0", "1", {} as never));
  assert.deepEqual(shown(engine, "1 + 2"), ["3"]);
});
