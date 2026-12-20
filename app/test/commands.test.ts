import assert from "node:assert/strict";
import { test } from "node:test";
import { assignmentSplit, canAddTotal, conversionPlan, naturalName, totalPlan, validName } from "../src/commands.ts";

test("a single assignment sign is found, comparisons are not", () => {
  assert.deepEqual(assignmentSplit("rent = 5"), { lhs: "rent ", rhs: " 5" });
  assert.equal(assignmentSplit("a == 5"), null);
  assert.equal(assignmentSplit("a != 5"), null);
  assert.equal(assignmentSplit("a <= 5"), null);
  assert.equal(assignmentSplit("a >= 5"), null);
});

test("names follow the evaluator's natural-name rules", () => {
  for (const name of ["x", "rent", "my rent", "цена", "a_b", "_"] ) {
    assert.equal(validName(name), true, name);
  }
  for (const name of ["2 rent", "my  rent!", "a b c d e f g", "", "a b c d e f g h i j k l m n o p q r s t u v w x y z zz zz zz zz zz"]) {
    assert.equal(validName(name), false, name);
  }
  assert.equal(naturalName("my rent"), "my rent");
});

test("subtotal commands fill empty lines and empty assignments", () => {
  assert.equal(canAddTotal(""), true);
  assert.equal(canAddTotal("   \t"), true);
  assert.equal(canAddTotal("rent ="), true);
  assert.equal(canAddTotal("rent = 5"), false);
  assert.equal(canAddTotal("1 + 1"), false);
  assert.deepEqual(totalPlan("", "subtotal"), { from: 0, to: 0, insert: "subtotal", caret: 8 });
  assert.deepEqual(totalPlan("  ", "grand total"), { from: 0, to: 2, insert: "grand total", caret: 11 });
  assert.deepEqual(totalPlan("rent =  ", "subtotal"), { from: 6, to: 8, insert: " subtotal", caret: 15 });
  assert.equal(totalPlan("rent = 5", "subtotal"), null);
});

test("converting keeps a named assignment's left side", () => {
  assert.deepEqual(conversionPlan("subtotal + 10%", "110"), { from: 0, to: 14, insert: "110", caret: 3 });
  assert.deepEqual(conversionPlan("my total = subtotal", "42.5"), { from: 10, to: 19, insert: " 42.5", caret: 15 });
});
