// Makes a release the app updates itself to (rust/app/src/update.rs).
//
//   node rust/tools/release.mjs --init-key            once: makes the release key
//   node rust/tools/release.mjs --notes "what's new"  a release
//   node rust/tools/release.mjs --dry                 build and sign only: no GitHub, no git
//
// A release:
//   1. raises rust/app/BUILD, builds the renderer and the release exe, and signs it;
//   2. uploads it as exiluator.exe to the GitHub Release build-<n> of dagthomas/exiluator
//      (gh CLI; github.com/dagthomas/exiluator/releases/latest/download/exiluator.exe is
//      always the newest, for handing out);
//   3. writes rust/craft-web/web/update/latest.json (build, URL, size, SHA-256, Ed25519
//      signature), commits it with BUILD and pushes. CI builds the site's image and halyard
//      deploys it to poe.dagthom.as; every app sees the update within six hours, or at its
//      next start.
//
// The private key stays at %APPDATA%\exiluator-release\update-key.pem, outside the repo: keep a
// copy somewhere safe. Without it no update can be signed; anyone with it can sign one.
// Its public half goes in rust/app/update-key.pub and is built into the exe.

import { execFileSync, execSync } from "node:child_process";
import { createHash, createPrivateKey, generateKeyPairSync, sign } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const REPO = "dagthomas/exiluator";
/// The git remote for github.com/dagthomas/exiluator in this checkout.
const REMOTE = process.env.EXILUATOR_REMOTE ?? "github";
const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const app = join(root, "rust", "app");
const keyDir = join(process.env.APPDATA ?? join(homedir(), ".config"), "exiluator-release");
const keyFile = join(keyDir, "update-key.pem");
const publicFile = join(app, "update-key.pub");
const latestFile = join(root, "rust", "craft-web", "web", "update", "latest.json");
const dry = process.argv.includes("--dry");
const arg = (name) => {
  const at = process.argv.indexOf(name);
  return at >= 0 ? process.argv[at + 1] : undefined;
};

if (process.argv.includes("--init-key")) {
  if (existsSync(keyFile)) {
    console.error(`${keyFile} exists already: delete it first to make a new key (old exes then can't update).`);
    process.exit(1);
  }
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  mkdirSync(keyDir, { recursive: true });
  writeFileSync(keyFile, privateKey.export({ format: "pem", type: "pkcs8" }), { mode: 0o600 });
  // The raw 32 bytes are the end of the SPKI encoding.
  const raw = publicKey.export({ format: "der", type: "spki" }).subarray(-32);
  writeFileSync(publicFile, raw.toString("hex") + "\n");
  console.log(`key made: ${keyFile}\npublic half: ${publicFile} (commit it, rebuild, and ship that exe once by hand)`);
  process.exit(0);
}

if (!existsSync(keyFile)) {
  console.error("No release key: run with --init-key first.");
  process.exit(1);
}
const run = (cmd, cwd = root) => execSync(cmd, { cwd, stdio: "inherit" });
if (!dry) {
  const dirty = execSync("git status --porcelain", { cwd: root }).toString().trim();
  if (dirty) {
    console.error("Commit or stash your changes first: the release is built from what is committed.\n" + dirty);
    process.exit(1);
  }
}

const build = Number(readFileSync(join(app, "BUILD"), "utf8").trim() || "0") + 1;
writeFileSync(join(app, "BUILD"), `${build}\n`);
console.log(`build ${build}`);

if (!process.argv.includes("--skip-renderer")) run("npx vite build", join(root, "renderer"));
run("cargo build --release", app);

const built = join(app, "target", "release", "poepricecheck.exe");
const exe = readFileSync(built);
const sha256 = createHash("sha256").update(exe).digest("hex");
const signature = sign(null, Buffer.from(`exiluator-update\n${build}\n${sha256}`), createPrivateKey(readFileSync(keyFile))).toString("hex");
const notes = arg("--notes") ?? "";
const tag = `build-${build}`;
const latest = {
  build,
  version: /^version = "(.+)"/m.exec(readFileSync(join(app, "Cargo.toml"), "utf8"))?.[1],
  url: `https://github.com/${REPO}/releases/download/${tag}/exiluator.exe`,
  size: exe.length,
  sha256,
  signature,
  notes,
  date: new Date().toISOString(),
};

if (dry) {
  console.log(JSON.stringify(latest, null, 2));
  console.log("dry run: nothing uploaded; BUILD was raised, put it back if you like");
  process.exit(0);
}

// The asset is named exiluator.exe in every release.
const staging = mkdtempSync(join(tmpdir(), "exiluator-"));
copyFileSync(built, join(staging, "exiluator.exe"));
execFileSync("gh", ["release", "create", tag, join(staging, "exiluator.exe"), "--repo", REPO, "--title", `Exiluator build ${build}`, "--notes", notes || `Build ${build}`], { stdio: "inherit" });

mkdirSync(dirname(latestFile), { recursive: true });
writeFileSync(latestFile, JSON.stringify(latest, null, 2) + "\n");
run(`git add rust/app/BUILD "${latestFile}"`);
execFileSync("git", ["commit", "-m", `release: build ${build}${notes ? `: ${notes}` : ""}`], { cwd: root, stdio: "inherit" });
// This checkout's branch (rust-port here) is main on GitHub.
run(`git push ${REMOTE} HEAD:main`);
console.log(`build ${build} released: ${latest.url}\nThe site deploys latest.json in a few minutes; apps update within six hours.`);
