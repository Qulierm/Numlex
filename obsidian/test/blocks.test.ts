import assert from "node:assert/strict";
import { test } from "node:test";
import { findBlocks } from "../src/blocks.ts";

const find = (text: string) => findBlocks(text.split("\n")).map(({ from, to }) => [from, to]);

test("finds the lines between the fences", () => {
  assert.deepEqual(find("Trip\n```numlex\n1 + 2\n3\n```\nEnd"), [[2, 4]]);
  assert.deepEqual(find("~~~ Numlex\n1\n~~~"), [[1, 2]]);
  assert.deepEqual(find("```numlex\n```"), [[1, 1]]);
});

test("leaves other code alone", () => {
  assert.deepEqual(find("```js\n1 + 2\n```"), []);
  assert.deepEqual(find("```numlexx\n1\n```"), []);
  assert.deepEqual(find("````md\n```numlex\n1\n```\n````\n```numlex\n2\n```"), [[6, 7]]);
});

test("a block being typed reaches the end", () => {
  assert.deepEqual(find("```numlex\n1\n2"), [[1, 3]]);
  assert.deepEqual(find("```numlex\n1\n~~~\n``\n2"), [[1, 5]]);
});
