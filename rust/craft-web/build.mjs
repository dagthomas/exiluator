// Builds the craft page for poe.dagthom.as into rust/craft-web/dist, to try it locally: the
// craft crate compiled to WebAssembly, the page, its fonts, the game icons and the app icon.
// The site itself is built by the Dockerfile beside this (CI), which does the same.
//
//   node rust/craft-web/build.mjs            (needs wasm-pack and the wasm32-unknown-unknown target)
//   node rust/craft-web/build.mjs --serve    and serve dist/ on http://localhost:8099 to try it

import { execSync } from "node:child_process";
import { cpSync, mkdirSync, rmSync, readFileSync, existsSync } from "node:fs";
import { createServer } from "node:http";
import { dirname, extname, join, normalize } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const rust = join(here, "..");
const dist = join(here, "dist");

execSync("wasm-pack build --target web --release --out-dir pkg --no-typescript", { cwd: here, stdio: "inherit" });

rmSync(dist, { recursive: true, force: true });
// The page, and update/latest.json (written by rust/tools/release.mjs).
cpSync(join(here, "web"), dist, { recursive: true });
mkdirSync(join(dist, "pkg"), { recursive: true });
mkdirSync(join(dist, "fonts"), { recursive: true });
for (const name of ["craft_web.js", "craft_web_bg.wasm"]) cpSync(join(here, "pkg", name), join(dist, "pkg", name));
const fonts = join(rust, "price-ui", "assets", "fonts");
for (const file of ["archivoblack/ArchivoBlack-Regular.ttf", "instrumentserif/InstrumentSerif-Italic.ttf", "spacemono/SpaceMono-Regular.ttf", "spacemono/SpaceMono-Bold.ttf"]) {
  cpSync(join(fonts, file), join(dist, "fonts", file.split("/")[1]));
}
cpSync(join(fonts, "spacemono", "OFL.txt"), join(dist, "fonts", "OFL.txt"));
cpSync(join(rust, "price-ui", "assets", "icons"), join(dist, "icons"), { recursive: true });
cpSync(join(rust, "assets", "exiluator.png"), join(dist, "exiluator.png"));
console.log(`built ${dist}`);

if (process.argv.includes("--serve")) {
  const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".png": "image/png", ".json": "application/json", ".ttf": "font/ttf" };
  createServer((req, res) => {
    const path = normalize(decodeURIComponent(new URL(req.url, "http://x").pathname)).replace(/^([/\\])+/, "");
    const file = join(dist, path || "index.html");
    if (!file.startsWith(dist) || !existsSync(file)) return res.writeHead(404).end();
    res.writeHead(200, { "Content-Type": types[extname(file)] ?? "application/octet-stream" }).end(readFileSync(file));
  }).listen(8099, "127.0.0.1", () => console.log("serving http://localhost:8099"));
}
