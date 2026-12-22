import assert from "node:assert/strict";
import { test } from "node:test";
import { linkTexts, printedLine } from "../src/printed.ts";

const M = "\uFFFC";
const joined = (parts: { text: string }[]) => parts.map(({ text }) => text).join("");

test("links are printed as their answers", () => {
  const lines = ["5", `${M} * 2 + ${M}`, `# ${M}`];
  const links = [
    { location: 2, text: "5", line: 1 },
    { location: 10, text: null, line: 7 },
    { location: 14, text: "$1,000", line: 1 },
  ];
  const texts = linkTexts(lines, links, (line) => `line ${line}`);
  assert.deepEqual(texts, [[], ["5", "line 7"], ["$1,000"]]);
  const parts = printedLine(lines[1]!, [["operator", 2, 3], ["number", 4, 5]], texts[1]!, true, false);
  assert.equal(joined(parts), "5 * 2 + line 7");
  assert.deepEqual(parts[1], { role: "operator", text: "*" });
  assert.equal(joined(printedLine(lines[1]!, [], texts[1]!, false, false)), "5 * 2 + line 7");
  assert.equal(joined(printedLine(lines[2]!, [], texts[2]!, true, true)), "$1,000");
});

test("a marker without a link is a question mark", () => {
  assert.deepEqual(linkTexts([M], [], String), [["?"]]);
});
