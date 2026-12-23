// Compares the engine in WebAssembly with the native one on the recordings of
// the Swift app. Both must give the same answers, colors included.
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { environment, readSettings } from "../app/src/settings.ts";
import { Engine } from "./src/engine.ts";

const root = new URL("..", import.meta.url);
const golden = (name, column) =>
  readFileSync(new URL(`crates/numlex-core/tests/golden/${name}.tsv`, root), "utf8")
    .split("\n").filter(Boolean).map((row) => row.split("\t")[column] ?? "");
const texts = new Set([
  ...golden("lines", 2), ...golden("temporal", 1), ...golden("finance", 1), ...golden("geo_weather", 1),
  ...[...golden("sheets", 4), ...golden("view", 4)].map((text) => text.replaceAll("\\n", "\n")),
]);
const settings = ["system", "standard", "westernEurope", "easternEurope"].map((region) => {
  const given = environment(readSettings({ region }));
  given.temporal.now = 1_700_000_000;
  given.today = [2023, 11, 14];
  return given;
});
// Random answers differ by design.
const contents = [...texts].filter((text) => !/rand|dice|roll|coin|shuffle|pick/i.test(text));
const requests = contents.map((content, index) =>
  JSON.stringify({ request: "edit", sheet: `sheet ${index}`, content, environment: settings[index % settings.length] }));
const rates = { USD: 1, EUR: 0.9, GBP: 0.8, JPY: 150.5, RUB: 80.25, UAH: 41, CHF: 0.88, CAD: 1.37, AUD: 1.5, CNY: 7.2 };
requests.unshift(JSON.stringify({ request: "rates", document: { result: "success", base_code: "USD", rates } }));
contents.unshift("the rates");

const native = spawnSync("cargo", ["run", "-q", "--release", "-p", "numlex-wasm", "--example", "answers"], {
  cwd: root, input: requests.join("\n"), encoding: "utf8", maxBuffer: 2 ** 30, stdio: ["pipe", "pipe", "inherit"],
});
if (native.status !== 0) process.exit(1);
const expected = native.stdout.trimEnd().split("\n");

let time = performance.now();
const engine = await Engine.load(readFileSync(new URL("dist/engine.wasm", import.meta.url)));
console.log(`started in ${(performance.now() - time).toFixed(0)} ms`);
time = performance.now();
const different = [];
let answered = 0;
requests.forEach((request, index) => {
  let given;
  try { given = engine.send(request); } catch (error) { given = String(error); }
  if (/"text":/.test(given)) answered++;
  if (given !== expected[index]) different.push({ content: contents[index], given, expected: expected[index] });
});
console.log(`${requests.length} sheets, ${answered} with answers, ${((performance.now() - time) / requests.length).toFixed(2)} ms each`);
console.log(`${different.length} different`);
for (const one of different.slice(0, 5)) console.log(one);
process.exitCode = different.length || expected.length !== requests.length ? 1 : 0;
