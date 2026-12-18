// Downloads the game icons the craft window shows into rust/price-ui/assets/icons, so they can
// be built into the exe: every base in the craft data, every currency and omen (orbs of each
// grade, bones, essences, reforging materials, catalysts…), every rune, soul core and idol,
// and every unique an Orb of Chance can give. Icon addresses come from the item data
// the renderer ships (renderer/public/data/en/items.ndjson).
//
//   node rust/craft/tools/fetch-icons.mjs           only what is missing
//   node rust/craft/tools/fetch-icons.mjs --all     everything again
//
// Writes icons/<hash>.png and icons/index.json ({ name: file }).

import { readFileSync, writeFileSync, mkdirSync, existsSync, readdirSync, rmSync } from "node:fs";
import { createHash } from "node:crypto";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const out = join(root, "rust", "price-ui", "assets", "icons");
const all = process.argv.includes("--all");

const craft = JSON.parse(readFileSync(join(root, "rust", "craft", "data", "craft-data.json"), "utf8"));
const items = readFileSync(join(root, "renderer", "public", "data", "en", "items.ndjson"), "utf8")
  .split("\n")
  .filter(Boolean)
  .map((line) => JSON.parse(line));

// Icon by name; the ITEM namespace wins over others of the same name.
const icons = new Map();
for (const item of items) {
  // Some items carry a placeholder (`%NOT_FOUND%`) instead of an icon.
  if (!item.icon?.startsWith("https://")) continue;
  if (item.namespace === "ITEM" || !icons.has(item.name)) icons.set(item.name, { url: item.icon, item });
}

// Items the game renamed that the item data still knows by their old name (patch 1.0.0c renamed
// the upgrading reforge materials): the new name gets the old one's icon. Drop an entry once
// items.ndjson has the new name.
const RENAMED = { "Sanguar Resin": "Crimson Copper", "Sanguar Thread": "Crimson Leather", "Sanguar Oil": "Crimson Silver" };
for (const [now, before] of Object.entries(RENAMED)) {
  if (!icons.has(now) && icons.has(before)) icons.set(now, icons.get(before));
}

const wanted = new Set(Object.keys(craft.bases));
for (const name of Object.keys(RENAMED)) wanted.add(name);
for (const e of craft.essences) wanted.add(e.name);
for (const name of Object.keys(craft.omens)) wanted.add(name);
for (const a of craft.augments ?? []) wanted.add(a.name);
for (const c of craft.currencies ?? []) wanted.add(c.name);
for (const names of Object.values(craft.uniques ?? {})) for (const name of names) wanted.add(name);
for (const [name, { item }] of icons) {
  const category = item.craftable?.category;
  if (category === "Currency" || category === "Omen") wanted.add(name);
}

const index = {};
const jobs = [];
let missing = 0;
for (const name of [...wanted].sort()) {
  const icon = icons.get(name);
  if (!icon) {
    missing++;
    continue;
  }
  const file = createHash("sha1").update(icon.url).digest("hex").slice(0, 16) + ".png";
  index[name] = file;
  if (all || !existsSync(join(out, file))) jobs.push({ name, url: icon.url, file });
}

mkdirSync(out, { recursive: true });
let done = 0;
let failed = 0;
async function worker() {
  for (let job = jobs.shift(); job; job = jobs.shift()) {
    try {
      const res = await fetch(job.url, { headers: { "User-Agent": "icon-fetch" } });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      writeFileSync(join(out, job.file), Buffer.from(await res.arrayBuffer()));
      done++;
    } catch (error) {
      failed++;
      delete index[job.name];
      console.error(`${job.name}: ${error.message}`);
    }
  }
}
await Promise.all([worker(), worker(), worker(), worker()]);

// Files no name points at any more go.
const kept = new Set(Object.values(index));
for (const file of readdirSync(out)) {
  if (file.endsWith(".png") && !kept.has(file)) rmSync(join(out, file));
}
writeFileSync(join(out, "index.json"), JSON.stringify(index, null, 0) + "\n");
console.log(`${Object.keys(index).length} icons (${done} downloaded, ${failed} failed, ${missing} names without an icon)`);
