// Builds ../data/craft-data.json: what the craft check needs to know about Path of Exile 2's
// items and modifiers.
//
//   node rust/craft/tools/build-craft-data.mjs [--repoe <dir with RePoE .min.json files>] [--skip-poe2db]
//
// Sources (both data-mined from the game files):
//   - RePoE's PoE2 export (https://repoe-fork.github.io/poe2/): bases, modifiers, tiers, the tags
//     that decide where a modifier can roll, omens.
//     Also: every rune, soul core and idol (augments) with its effect per slot, the uniques of
//     each base (what an Orb of Chance can give; from the renderer's items.ndjson), and every other currency applied to an item,
//     with its in-game description and the item it goes on.
//   - poe2db (https://poe2db.tw/us/): the real spawn weights (RePoE only says 0 or 1), one page per
//     item class and defence type, and which essence guarantees which modifier.
// Run it after a game patch, then rebuild the app. When poe2db cannot be read, the weights and
// essences of the file already there are kept.

import { mkdir, readFile, rename, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const REPOE = "https://repoe-fork.github.io/poe2";
const POE2DB = "https://poe2db.tw/us/";
const AGENT = { "User-Agent": "Mozilla/5.0 (craft data build; a few requests after each patch)" };
const OUTPUT = join(dirname(fileURLToPath(import.meta.url)), "..", "data", "craft-data.json");

const arg = (name) => {
  const at = process.argv.indexOf(name);
  return at > 0 ? process.argv[at + 1] : undefined;
};
const repoeDir = arg("--repoe");
const skipPoe2db = process.argv.includes("--skip-poe2db");

async function repoe(file) {
  if (repoeDir) return readFile(join(repoeDir, file), "utf8");
  const res = await fetch(`${REPOE}/${file}`, { headers: AGENT });
  if (!res.ok) throw new Error(`RePoE ${file}: HTTP ${res.status}`);
  return res.text();
}

async function poe2db(page) {
  const res = await fetch(POE2DB + page, { headers: AGENT });
  if (!res.ok) throw new Error(`poe2db ${page}: HTTP ${res.status}`);
  return res.text();
}

const pause = (ms) => new Promise((done) => setTimeout(done, ms));

async function previous() {
  try {
    return JSON.parse(await readFile(OUTPUT, "utf8"));
  } catch {
    return null;
  }
}

// ---- RePoE --------------------------------------------------------------------------------

const version = (await repoe("version.txt").catch(() => "unknown")).trim();
const rawMods = JSON.parse(await repoe("mods.min.json"));
const rawBases = JSON.parse(await repoe("base_items.min.json"));

/** "[Tag|Shown]" and "[Shown]" game markup, down to the shown text. */
const unmark = (text) => text.replace(/\[(?:[^\]|]*\|)?([^\]]*)\]/g, "$1");

// Item domains that take prefixes and suffixes in PoE2. The others in the export are left
// over from PoE1.
const DOMAINS = new Set(["item", "misc", "area", "flask", "tablet", "assassin_coin"]);
// Classes kept for the domains shared with things that are not items.
const ONLY_CLASSES = {
  misc: ["Jewel"],
  area: ["Map"],
  flask: ["LifeFlask", "ManaFlask", "UtilityFlask"],
  tablet: ["TowerAugmentation"],
  assassin_coin: ["AssassinCoin"],
};
const NEVER_CLASSES = new Set(["HiddenItem", "FishingRod"]);

// Waystone modifiers carry bonuses that the game shows in the waystone's header, not on the
// modifier: those lines are dropped from the modifier's text.
const HEADER_BONUS =
  /(more Waystones found in Area|more Effectiveness|more Rarity of Items found in this Area|more Pack size|more Magic and Rare Monsters|more chance of Monster Modifiers)$/;

const modText = (m) =>
  unmark(m.text ?? "")
    .split("\n")
    .filter((line) => m.domain !== "area" || !HEADER_BONUS.test(line))
    .join("\n");

const LORDS = { ulaman_mod: "Ulaman", amanamu_mod: "Amanamu", kurgal_mod: "Kurgal" };

function mod(id, m) {
  const out = {
    id,
    name: m.name ?? "",
    kind: m.generation_type,
    domain: m.domain,
    family: m.type,
    groups: m.groups ?? [],
    level: m.required_level ?? 1,
    text: modText(m),
    spawn: (m.spawn_weights ?? []).map((w) => [w.tag, w.weight]),
  };
  const lord = (m.spawn_weights ?? []).map((w) => LORDS[w.tag]).find(Boolean);
  if (lord) out.lord = lord;
  return out;
}

const allMods = Object.entries(rawMods);
const affixes = allMods
  .filter(([, m]) => DOMAINS.has(m.domain) && (m.generation_type === "prefix" || m.generation_type === "suffix"))
  .map(([id, m]) => mod(id, m));
// What a Vaal Orb can add.
const corruptions = allMods
  .filter(([, m]) => (m.domain === "item" || m.domain === "misc") && m.generation_type === "corrupted")
  .map(([id, m]) => mod(id, m));
// What an abyssal bone can add, revealed at the Well of Souls. Breach ones belong to a different
// bone (the Altered Collarbone) and are left out.
const desecrated = allMods
  .filter(([, m]) => m.domain === "desecrated" && (m.generation_type === "prefix" || m.generation_type === "suffix"))
  .filter(([, m]) => !(m.spawn_weights ?? []).some((w) => w.tag === "breach_desecration"))
  .map(([id, m]) => mod(id, m));
// What a Bloodmark becomes at the Reforging Bench.
const bloodforged = allMods
  .filter(([, m]) => m.domain === "conquerors" && m.generation_type === "suffix")
  .map(([id, m]) => mod(id, m));

/** Same rule as the crate's `rolls_on`: the first spawn tag the base has decides. */
function rollsOn(m, base) {
  if (m.domain !== base.domain && m.domain !== "desecrated" && m.domain !== "conquerors") return false;
  for (const [tag, weight] of m.spawn) if (base.tags.includes(tag)) return weight > 0;
  return false;
}

const bases = {};
for (const b of Object.values(rawBases)) {
  if (!DOMAINS.has(b.domain) || b.release_state !== "released" || !b.name) continue;
  const only = ONLY_CLASSES[b.domain];
  if (only ? !only.includes(b.item_class) : NEVER_CLASSES.has(b.item_class)) continue;
  const base = { class: b.item_class, domain: b.domain, tags: b.tags ?? [], level: b.drop_level ?? 1 };
  if (!affixes.some((m) => rollsOn(m, base))) continue;
  const p = b.properties ?? {};
  const top = (v) => (typeof v === "object" && v !== null ? v.max : v);
  const props = {};
  if (p.armour) props.armour = top(p.armour);
  if (p.evasion) props.evasion = top(p.evasion);
  if (p.energy_shield) props.energy_shield = top(p.energy_shield);
  if (p.physical_damage_max) props.physical = [p.physical_damage_min, p.physical_damage_max];
  if (p.attack_time) props.attacks_per_second = Math.round(100000 / p.attack_time) / 100;
  if (p.critical_strike_chance) props.crit = p.critical_strike_chance / 100;
  base.props = props;
  bases[b.name] = base;
}

const baseList = Object.values(bases);
const used = (list) => list.filter((m) => baseList.some((b) => rollsOn(m, b)));

const omens = Object.fromEntries(
  Object.values(rawBases)
    .filter((b) => b.item_class === "Omen" && b.release_state === "released" && b.name?.startsWith("Omen of"))
    .map((b) => [b.name, unmark(b.properties?.description ?? "").replace(/\s+/g, " ").trim()]),
);

// Uniques by base: what an Orb of Chance can turn a Normal item into. RePoE's uniques carry no
// base, so they come from the item data the renderer ships.
const ITEMS_NDJSON = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..", "renderer", "public", "data", "en", "items.ndjson");
const uniques = {};
// Every item name PoE2 has: the export still lists Path of Exile 1 currencies.
const poe2Items = new Set();
for (const line of (await readFile(ITEMS_NDJSON, "utf8")).split("\n")) {
  if (!line.trim()) continue;
  const item = JSON.parse(line);
  poe2Items.add(item.name);
  const base = item.unique?.base;
  if (item.namespace !== "UNIQUE" || !base || !item.name) continue;
  (uniques[base] ??= []).includes(item.name) || uniques[base].push(item.name);
}

// Augments: runes, soul cores, idols, abyssal eyes. What each adds, by slot category.
const rawAugments = JSON.parse(await repoe("augments.min.json"));
const augments = [];
for (const [id, a] of Object.entries(rawAugments)) {
  const b = rawBases[id];
  if (!b?.name || b.release_state === "unreleased") continue;
  const effects = Object.entries(a.categories ?? {}).map(([category, c]) => {
    const effect = { category, text: unmark((c.stat_text ?? []).join("\n")) };
    if (c.bonded_stat_text?.length) effect.bonded = unmark(c.bonded_stat_text.join("\n"));
    return effect;
  });
  if (!effects.length) continue;
  const out = { name: b.name, kind: unmark(a.type_name ?? ""), level: a.required_level ?? b.requirements?.level ?? 1, effects };
  if (a.limit && a.limit !== "1") out.limit = unmark(a.limit);
  augments.push(out);
}
augments.sort((x, y) => x.kind.localeCompare(y.kind) || x.level - y.level || x.name.localeCompare(y.name));

// Every currency that is applied to an item, as the game describes it: "Right click this item
// then left click <target> to apply it."
const currencies = [];
for (const b of Object.values(rawBases)) {
  if (b.item_class !== "StackableCurrency" || b.release_state !== "released" || !poe2Items.has(b.name)) continue;
  const directions = (b.properties?.directions ?? "").replace(/\s+/g, " ").trim();
  const target = /left click (?:on )?(.+?) to apply it/i.exec(directions)?.[1];
  if (!target) continue;
  currencies.push({
    name: b.name,
    text: unmark(b.properties?.description ?? "").replace(/\r/g, "").trim(),
    directions,
    target: target.trim(),
  });
}
currencies.sort((x, y) => x.name.localeCompare(y.name));

// ---- poe2db ---------------------------------------------------------------------------------

const html = (s) =>
  s
    .replace(/<br\s*\/?>/g, " ")
    .replace(/<[^>]+>/g, "")
    .replace(/&amp;/g, "&")
    .replace(/&#0?39;|&apos;/g, "'")
    .replace(/&quot;/g, '"')
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/\s+/g, " ")
    .trim();

/** A modifier text with every number as "#", to match texts from the two sources. */
const shape = (text) => html(text).replace(/[—–]/g, "-").replace(/\d+(?:\.\d+)?/g, "#").replace(/\s+/g, " ").toLowerCase();

/** The JSON array that starts at `from` (its "["), read bracket by bracket. */
function arrayAt(page, from) {
  let depth = 0;
  let quoted = false;
  for (let i = from; i < page.length; i++) {
    const ch = page[i];
    if (quoted) {
      if (ch === "\\") i++;
      else if (ch === '"') quoted = false;
    } else if (ch === '"') quoted = true;
    else if (ch === "[") depth++;
    else if (ch === "]" && --depth === 0) return JSON.parse(page.slice(from, i + 1));
  }
  throw new Error("unterminated array");
}

/** A poe2db class page: its modifier lists by name ("normal", "desecrated"…) and its `opt`. */
function classPage(page) {
  const lists = {};
  for (const hit of page.matchAll(/"(\w+)":\[\{"Name"/g)) {
    const list = arrayAt(page, page.indexOf("[", hit.index));
    (lists[hit[1]] ??= []).push(...list);
  }
  const opt = /"opt":(\{[^{}]*\})/.exec(page);
  return { lists, opt: opt ? JSON.parse(opt[1]) : null };
}

async function weightsFromPoe2db(mods) {
  const index = await poe2db("Modifiers");
  const pages = [...new Set([...index.matchAll(/href="\/us\/([^"#]+)#ModifiersCalc"/g)].map((m) => m[1]))];
  if (pages.length < 40) throw new Error(`only ${pages.length} class pages: has the layout changed?`);

  const byKey = new Map();
  for (const m of mods) {
    const key = `${m.kind}|${m.name}|${m.level}`;
    byKey.set(key, [...(byKey.get(key) ?? []), m]);
  }

  const perPage = {};
  const pageOf = {};
  let matched = 0;
  let missed = 0;
  for (const name of pages) {
    await pause(800);
    const { lists, opt } = classPage(await poe2db(name));
    if (!opt?.ItemClassesCode || !lists.normal) continue;
    const pageBases = Object.entries(bases).filter(
      ([baseName, b]) =>
        b.class === opt.ItemClassesCode && (!opt.tags || b.tags.includes(opt.tags)) && (!opt.BaseItemName || baseName === opt.BaseItemName),
    );
    if (!pageBases.length) continue;
    const weights = {};
    for (const row of lists.normal) {
      const kind = row.ModGenerationTypeID === "1" ? "prefix" : row.ModGenerationTypeID === "2" ? "suffix" : null;
      let found = (byKey.get(`${kind}|${row.Name}|${row.Level}`) ?? []).filter((m) =>
        (row.ModFamilyList ?? []).every((g) => m.groups.includes(g)),
      );
      if (found.length > 1) found = found.filter((m) => pageBases.some(([, b]) => rollsOn(m, b)));
      if (found.length > 1) found = found.filter((m) => shape(m.text.replace(/\n/g, " ")) === shape(row.str ?? ""));
      if (found.length !== 1) {
        missed++;
        continue;
      }
      // poe2db shows unknown weights as the number 1.
      weights[found[0].id] = typeof row.DropChance === "string" ? Number(row.DropChance) : null;
      matched++;
    }
    perPage[name] = weights;
    for (const [baseName] of pageBases) pageOf[baseName] ??= name;
    process.stdout.write(".");
  }
  process.stdout.write("\n");
  if (matched < 2000) throw new Error(`only ${matched} weights matched: has the layout changed?`);

  // Each modifier's most frequent weight across pages: used where a page has none for it.
  const tally = {};
  for (const weights of Object.values(perPage))
    for (const [id, w] of Object.entries(weights)) if (w !== null) (tally[id] ??= {})[w] = (tally[id][w] ?? 0) + 1;
  const usual = Object.fromEntries(
    Object.entries(tally).map(([id, counts]) => [id, Number(Object.entries(counts).sort((a, b) => b[1] - a[1])[0][0])]),
  );
  // Pages where poe2db knows few weights: their modifiers take their usual weight instead, and
  // the window says the chances are estimated.
  const estimated = [];
  for (const [name, weights] of Object.entries(perPage)) {
    const values = Object.values(weights);
    if (values.length && values.filter((w) => w === null).length / values.length > 0.5) {
      estimated.push(name);
      for (const id of Object.keys(weights)) if (weights[id] === null) delete weights[id];
    }
  }
  // Pages keep only what differs from the usual weight.
  const pagesOut = {};
  for (const [name, weights] of Object.entries(perPage)) {
    const differs = Object.entries(weights).filter(([id, w]) => (usual[id] ?? null) !== w);
    if (differs.length) pagesOut[name] = Object.fromEntries(differs);
  }
  console.log(`poe2db: ${pages.length} pages, ${matched} weights matched, ${missed} rows not matched`);
  return { usual, pages: pagesOut, page_of: pageOf, estimated };
}

// Essence targets as poe2db names them, and the item classes behind each.
const ONE_HAND = ["One Hand Sword", "One Hand Axe", "One Hand Mace", "Claw", "Dagger", "Spear", "Flail"];
const TWO_HAND = ["Two Hand Sword", "Two Hand Axe", "Two Hand Mace", "Warstaff", "Talisman"];
const RANGED = ["Bow", "Crossbow"];
const SHIELDS = ["TowerShield", "Targe", "CrestShield", "Buckler"];
const ARMOUR = ["Body Armour", "Helmet", "Gloves", "Boots", ...SHIELDS];
const TARGETS = {
  "One Handed Melee Weapon": ONE_HAND,
  "Two Handed Melee Weapon": TWO_HAND,
  "Melee Weapon": [...ONE_HAND, ...TWO_HAND],
  "Ranged Weapon": RANGED,
  "Martial Weapon": [...ONE_HAND, ...TWO_HAND, ...RANGED],
  Bow: ["Bow"],
  Crossbow: ["Crossbow"],
  Trap: ["TrapTool"],
  Staff: ["Staff"],
  Wand: ["Wand"],
  Focus: ["Focus"],
  Sceptre: ["Sceptre"],
  Quiver: ["Quiver"],
  Shield: SHIELDS,
  "Body Armour": ["Body Armour"],
  Helmet: ["Helmet"],
  Gloves: ["Gloves"],
  Boots: ["Boots"],
  Amulet: ["Amulet"],
  Ring: ["Ring"],
  Belt: ["Belt"],
  Armour: ARMOUR,
  Jewellery: ["Amulet", "Ring"],
  Equipment: [...ONE_HAND, ...TWO_HAND, ...RANGED, "Wand", "Staff", "Sceptre", "TrapTool", "Focus", "Quiver", ...ARMOUR, "Amulet", "Ring", "Belt"],
};

async function essencesFromPoe2db() {
  const page = await poe2db("Essence");
  const textKind = new Map();
  for (const m of Object.values(rawMods)) {
    if ((m.domain !== "item" && m.domain !== "misc") || (m.generation_type !== "prefix" && m.generation_type !== "suffix")) continue;
    const key = unmark(m.text ?? "").replace(/[–—]/g, "-").replace(/\s+/g, " ").trim();
    if (key && !textKind.has(key)) textKind.set(key, m.generation_type);
  }
  const found = new Map();
  for (const block of page.split('<div class="flex-grow-1 ms-2">').slice(1)) {
    const name = html(block.match(/height="16" \/>([^<]+)<\/a>/)?.[1] ?? "");
    if (!name.includes("Essence") || found.has(name)) continue;
    const lines = [...block.matchAll(/<div class="explicitMod">(.*?)<\/div>/gs)].map((m) => html(m[1]));
    if (lines.length < 2) continue;
    const [effect, ...rest] = lines;
    const targets = [];
    for (const line of rest) {
      const at = line.indexOf(": ");
      if (at < 0) continue;
      const classes = [
        ...new Set(
          line
            .slice(0, at)
            .split(/, | or /)
            .flatMap((target) => TARGETS[target] ?? (console.warn(`essence target not known: "${target}"`), [])),
        ),
      ];
      const text = line.slice(at + 2).replace(/[–—]/g, "-").trim();
      // "+X to Strength, Dexterity or Intelligence" is one of the attribute suffixes.
      const kind = textKind.get(text) ?? (/Strength, Dexterity or Intelligence/.test(text) ? "suffix" : null);
      targets.push({ classes, text, kind });
    }
    const tier = /^Lesser /.test(name)
      ? "lesser"
      : /^Greater /.test(name)
        ? "greater"
        : /^Perfect /.test(name)
          ? "perfect"
          : effect.startsWith("Removes")
            ? "corrupted"
            : "normal";
    found.set(name, { name, tier, effect, targets });
  }
  if (found.size < 50) throw new Error(`only ${found.size} essences: has the layout changed?`);
  return [...found.values()];
}

// ---- out ------------------------------------------------------------------------------------

const mods = used(affixes);
const old = await previous();
let weights = old?.weights ?? null;
let essences = old?.essences ?? [];
if (!skipPoe2db) {
  try {
    weights = await weightsFromPoe2db(mods);
  } catch (error) {
    console.warn(`weights not updated (${error.message}): ${weights ? "keeping the previous ones" : "none"}`);
  }
  try {
    essences = await essencesFromPoe2db();
  } catch (error) {
    console.warn(`essences not updated (${error.message}): keeping the previous ones`);
  }
}

const data = {
  schema: 1,
  game_version: version,
  generated_at: new Date().toISOString(),
  bases,
  mods,
  corruptions: used(corruptions),
  desecrated: used(desecrated),
  bloodforged: used(bloodforged),
  essences,
  omens,
  weights,
  uniques,
  augments,
  currencies,
};
await mkdir(dirname(OUTPUT), { recursive: true });
await writeFile(`${OUTPUT}.tmp`, JSON.stringify(data));
await rename(`${OUTPUT}.tmp`, OUTPUT);
console.log(
  `PoE2 ${version}: ${Object.keys(bases).length} bases, ${data.mods.length} mods, ${data.corruptions.length} corruptions, ` +
    `${data.desecrated.length} desecrated, ${data.bloodforged.length} bloodforged, ${essences.length} essences, ` +
    `${Object.keys(omens).length} omens, ${Object.keys(uniques).length} bases with uniques, ${augments.length} augments, ` +
    `${currencies.length} other currencies -> ${OUTPUT}`,
);
