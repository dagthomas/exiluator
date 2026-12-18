// Copies every item text found in the original's test suite into corpus/spec-NNN.txt.
// Run: node rust-harness/extract-corpus.mjs
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const specs = path.join(here, "../specs");
const out = path.join(here, "corpus");
fs.mkdirSync(out, { recursive: true });

const files = fs
  .readdirSync(specs, { recursive: true })
  .filter((f) => String(f).endsWith(".ts"))
  .sort();
const seen = new Set();
for (const file of files) {
  const source = fs.readFileSync(path.join(specs, String(file)), "utf8");
  for (const match of source.matchAll(/`((?:[^`\\]|\\.)*)`/gs)) {
    const raw = match[1];
    if (raw.includes("${") || !/Rarity: |Item Class: /.test(raw)) continue;
    // Evaluate the escapes the way the template literal would.
    const text = Function("return `" + raw + "`")().replace(/\r\n/g, "\n");
    seen.add(text);
  }
}
let n = 0;
for (const text of seen) {
  n += 1;
  fs.writeFileSync(path.join(out, `spec-${String(n).padStart(3, "0")}.txt`), text);
}
process.stdout.write(`${n} items written to corpus/\n`);
