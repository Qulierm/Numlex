import assert from "node:assert/strict";
import { test } from "node:test";
import { RatesKeeper } from "../src/rates.ts";
import type { KeptRates, RatesDocument } from "../src/rates.ts";

const MINUTE = 60_000;
const NOW = 1_800_000_000_000;
const good: RatesDocument = { result: "success", base_code: "USD", rates: { USD: 1, EUR: 0.9 } };

function setUp(kept?: unknown) {
  const seen = { downloads: 0, changes: 0, saved: undefined as KeptRates | undefined, answer: good as RatesDocument | Error };
  const keeper = new RatesKeeper({
    download: async () => {
      seen.downloads++;
      if (seen.answer instanceof Error) throw seen.answer;
      return seen.answer;
    },
    use: (document) => document.result === "success",
    load: () => kept,
    save: (rates) => void (seen.saved = rates),
    changed: () => void seen.changes++,
  });
  keeper.restore();
  return { keeper, seen };
}

test("downloads once an hour", async () => {
  const { keeper, seen } = setUp();
  await keeper.refresh(NOW);
  await keeper.refresh(NOW + 59 * MINUTE);
  assert.deepEqual([seen.downloads, seen.changes, keeper.fetchedAt], [1, 1, NOW]);
  assert.deepEqual(seen.saved, { document: good, fetchedAt: NOW });
  await keeper.refresh(NOW + 60 * MINUTE);
  assert.equal(seen.downloads, 2);
});

test("starts with the kept rates", async () => {
  const { keeper, seen } = setUp({ document: good, fetchedAt: NOW });
  await keeper.refresh(NOW + 5 * MINUTE);
  assert.deepEqual([seen.downloads, keeper.fetchedAt], [0, NOW]);
  for (const damaged of [null, "text", {}, { fetchedAt: NOW }, { document: { result: "error" }, fetchedAt: NOW }]) {
    assert.equal(setUp(damaged).keeper.fetchedAt, 0);
  }
});

test("offline it keeps the rates and tries every minute", async () => {
  const { keeper, seen } = setUp({ document: good, fetchedAt: NOW });
  seen.answer = new Error("offline");
  await keeper.refresh(NOW + 61 * MINUTE);
  await keeper.refresh(NOW + 61.5 * MINUTE);
  await keeper.refresh(NOW + 62 * MINUTE);
  assert.deepEqual([seen.downloads, seen.changes, keeper.fetchedAt], [2, 0, NOW]);
  seen.answer = { ...good, result: "error" };
  await keeper.refresh(NOW + 63 * MINUTE);
  assert.deepEqual([seen.saved, keeper.fetchedAt], [undefined, NOW]);
});

test("a clock that was set back does not stop it", async () => {
  const { keeper, seen } = setUp({ document: good, fetchedAt: NOW });
  await keeper.refresh(NOW - 24 * 60 * MINUTE);
  assert.equal(seen.downloads, 1);
});
