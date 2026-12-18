// Writes each language's client_strings.js as client_strings.json beside it, for the
// Rust side, which cannot import a JS module. A regular expression becomes
// `{ "regex": source, "flags": flags }`.
// Run: node rust-harness/client-strings-json.mjs
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const data = path.join(here, "../public/data");
const kinds = new Set();
for (const lang of fs.readdirSync(data)) {
  const file = path.join(data, lang, "client_strings.js");
  if (!fs.existsSync(file)) continue;
  const dict = (await import(pathToFileURL(file).href)).default;
  const out = {};
  for (const [key, value] of Object.entries(dict)) {
    if (value instanceof RegExp) {
      kinds.add("regexp");
      out[key] = { regex: value.source, flags: value.flags };
    } else {
      kinds.add(Array.isArray(value) ? "array" : typeof value);
      out[key] = value;
    }
  }
  fs.writeFileSync(
    path.join(data, lang, "client_strings.json"),
    JSON.stringify(out, null, 1),
  );
}
process.stdout.write(`value kinds: ${[...kinds].join(", ")}\n`);
