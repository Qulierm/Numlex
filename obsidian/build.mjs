// One `main.js`, as Obsidian wants it, with the engine inside.
import { build } from "esbuild";
import { copyFile } from "node:fs/promises";

await build({
  entryPoints: ["src/main.ts"],
  outfile: "dist/main.js",
  bundle: true,
  format: "cjs",
  target: "es2021",
  minify: true,
  loader: { ".wasm": "binary" },
  external: ["obsidian", "electron", "@codemirror/*", "@lezer/*"],
  logLevel: "info",
});
for (const file of ["manifest.json", "styles.css"]) await copyFile(file, `dist/${file}`);
