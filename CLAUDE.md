# Exiluator: updating assets

Exiluator is a fork of Exiled Exchange 2. The `rust/` folder is the Rust port (branch
`rust-port`): `rust/app` is the app, a webview around the Vue renderer. `rust/price-ui` holds
the native price and craft windows, run from the same exe as `poepricecheck.exe --price-ui`.

Almost every asset is **built into the exe** (`include_str!`, `include_bytes!`, rust-embed).
So after changing one, rebuild: a changed file on disk does nothing until the build.

## What lives where

| Asset | Where | Made by | Built into |
|---|---|---|---|
| Item, stat and client-string data | `renderer/public/data/<lang>/*.ndjson`, `client_strings.json` | upstream Exiled Exchange 2 (not generated here) | renderer bundle; `price-ui` (English) |
| Renderer index files | `renderer/public/data/<lang>/*.index.bin` | `renderer/src/assets/make-index-files.mjs`, run by every Vite build | renderer bundle |
| Craft data (bases, mods, spawn weights, essences, omens, uniques by base, runes/soul cores/idols, every other currency) | `rust/craft/data/craft-data.json` | `rust/craft/tools/build-craft-data.mjs` | `craft` crate |
| Game icons for the craft window | `rust/price-ui/assets/icons/*.png` + `index.json` | `rust/craft/tools/fetch-icons.mjs` | `price-ui` (via `build.rs`) |
| Fonts | `rust/price-ui/assets/fonts/` | by hand | `price-ui` |
| Exiluator app icon | `rust/assets/exiluator.png`, `.ico` (copies in `renderer/public/`) | `rust/assets/make_icon.py` (Pillow) | app, `price-ui` |
| Built renderer | `renderer/dist` | `npx vite build` in `renderer` | app (rust-embed, release builds) |

## After a game patch

Run these in order, from the repo root:

1. **Item data.** Take the new `renderer/public/data` from upstream (merge its "data update"
   commit). Don't edit the `.ndjson` files by hand; upstream regenerates them.

2. **Craft data.** This fetches RePoE (`repoe-fork.github.io/poe2`), and poe2db for the spawn
   weights: 63 class pages plus the essence page, 0.8 s apart. It takes about a minute and
   needs no keys.
   ```
   node rust/craft/tools/build-craft-data.mjs
   ```
   Check its summary line. A big jump in `rows not matched` means poe2db changed its page
   layout, and the parser in the script needs fixing.
   - It runs after step 1: the uniques of each base (for the Orb of Chance) and the list of
     PoE2 currencies come from `renderer/public/data/en/items.ndjson`.
   - `--skip-poe2db` keeps the old weights and fetches only RePoE (quick, for testing).

3. **Icons.** This downloads only what's missing: icons of bases that are new to the craft
   data or `items.ndjson`.
   ```
   node rust/craft/tools/fetch-icons.mjs          # only what is missing
   node rust/craft/tools/fetch-icons.mjs --all    # everything again (art changed)
   ```
   - It runs after step 2, because it reads the bases, augments, uniques and currencies
     from `craft-data.json`.
   - It also deletes icon files that no name points at any more.
   - `RENAMED` in the script gives items the game renamed (Sanguar Resin, Thread and Oil) the
     icon of their old name, which upstream's item data still uses. Drop an entry once
     `items.ndjson` has the new name.
   - "names without an icon" counts items whose icon in `items.ndjson` is the
     `%NOT_FOUND%` placeholder. That's normal; those show an empty slot.

4. **Check and build.**
   ```
   cd rust/craft    && cargo test                     # the crafting rules still hold on the new data
   cd rust/price-ui && cargo clippy && cargo build
   cd renderer      && npx vue-tsc --noEmit && npx vite build
   cd rust/app      && cargo test && cargo build --release
   ```
   - Build the renderer before the release app: the app embeds `renderer/dist`.
   - `rust/app` links `price-ui`, which links `craft`, so the app build picks up the new data
     and icons.
   - `cargo clippy` only checks the code. It doesn't rebuild the exe, so run `cargo build`
     before testing the window.

5. **Look at it.** Open the craft window on an item, without the game, against any app port:
   ```
   price-ui.exe --port=<app port> --craft-demo=<item.txt>
   ```
   - `item.txt` is an item copied in game with Ctrl+Alt+C (the advanced copy).
   - `POEPRICECHECK_UI_PIN=1` keeps the window where it opens.
   - `POEPRICECHECK_UI_LOG=<file>` writes the window's log.

## The site and releases

GitHub: `dagthomas/exiluator` (public). This checkout's `rust-port` branch is `main` there
(remote `github`; `origin` is the local copy of upstream Exiled Exchange 2). Push with
`git push github HEAD:main`.

- **poe.dagthom.as** serves the web craft check and `update/latest.json`. It's deployed by
  halyard (`X:\KODE\halyard`, `apps/exiluator`) to k3s: a push to `main` that touches the site
  makes CI (`.github/workflows/halyard-image.yml`) build `rust/craft-web/Dockerfile` into
  `ghcr.io/dagthomas/exiluator:<sha>`. Kargo then promotes it and Argo CD deploys it, a few
  minutes in all. Nothing is copied to the server by hand.
  - The page (`rust/craft-web/web/`) is plain JS around the `craft` crate compiled to
    WebAssembly (`rust/craft-web/src`). `node rust/craft-web/build.mjs --serve` builds it into
    `rust/craft-web/dist/` and serves it on http://localhost:8099 to try it (needs
    `wasm-pack`).
  - In the app, Ctrl+Alt+B (`webCraftKey`) opens `https://poe.dagthom.as/#i=<item>`: the item
    text, deflated and base64url-encoded. Browsers don't send what follows `#`, so the server
    never sees items. `POEPRICECHECK_WEB_CRAFT=<url>` points the app at another copy.
- **Releases** (`rust/tools/release.mjs`, `rust/app/src/update.rs`). From a clean tree:
  ```
  node rust/tools/release.mjs --notes "what changed"
  ```
  - This raises `rust/app/BUILD`, builds the renderer and the release exe, and signs it. It
    uploads the exe as `exiluator.exe` to the GitHub Release `build-<n>`, then commits
    `rust/craft-web/web/update/latest.json` and pushes, which deploys the site.
    `--dry` only builds and signs.
  - For handing out:
    https://github.com/dagthomas/exiluator/releases/latest/download/exiluator.exe
  - Apps check 20 s after starting, then every 6 h. They take an update only from the
    project's GitHub Releases (or next to `latest.json`), check its size, SHA-256 and Ed25519
    signature, and swap it in for the running exe. The tray then shows "Restart to update";
    otherwise the new build runs from the next start. There's no pop-up, because a pop-up
    would pull the game out of fullscreen.
  - The signing key is `%APPDATA%\exiluator-release\update-key.pem`, outside the repo; keep a
    copy somewhere safe. Its public half, `rust/app/update-key.pub`, is built into the exe.
    Without the key no update can be signed, and a new key means old exes stop updating.
  - `POEPRICECHECK_UPDATE=off` turns updates off. `POEPRICECHECK_UPDATE_URL` points them at
    another `latest.json` (debug builds only check when it's set).
- **Microsoft Store** (Partner Center product 9PB0MV2G4DDR, https://apps.microsoft.com/detail/9PB0MV2G4DDR).
  `node rust/tools/msix.mjs` builds the exe into `rust/app/target/store` and packs
  `rust/app/target/msix/Exiluator-<build>.msix` (version `1.0.<build>.0`). In Partner Center, start a
  new submission, upload it under Packages (drag it in: it's too big for automated upload), and
  submit. The Store signs it. Store copies don't update themselves (`update::from_store`), so
  every release that should reach Store users needs a Store submission too. The privacy policy
  it links to is `rust/craft-web/web/privacy.html`; keep it true when the app starts talking to
  a new server.
- **Not in the repo:** the recorded test data (`rust/fixtures/`,
  `rust/logic-rs/cases.jsonl`), which `renderer/rust-harness/gen-fixtures.mjs` regenerates. It's
  too big, and recorded trade listings carry other players' account names. The tests that read
  it need it regenerated first.

## Things to know

- **Commit the generated files.** That's `craft-data.json` (about 1.3 MB) and
  `rust/price-ui/assets/icons/` (about 23 MB, around 1,440 files). The build reads them from
  the repo and doesn't fetch them.
- **Trying new item data without a rebuild.** Set `POEPRICECHECK_DATA` to a
  `renderer/public/data` folder. `price-ui` then reads the `.ndjson` files from that folder
  instead of its built-in copy. This works for the item data only: craft data and icons still
  need a rebuild.
- **Icons missing from the exe** (a base newer than the last `fetch-icons` run) are downloaded
  at runtime through the app's proxy (`/proxy/web.poecdn.com/...`, allowed in
  `rust/app/src/server.rs`). They are cached in `%APPDATA%\poepricecheck\icons`. The window
  has no TLS of its own, so every web request goes through the app.
- **Licences.** The project is MIT. Don't copy code or data from GPL projects (LazyPoe and
  others); generate data from RePoE and poe2db with the scripts above. Game icons are Grinding
  Gear Games' art, kept in the repo and exe (credited in the README; the site says it isn't
  affiliated with GGG).
- **English only.** The craft window parses the English game client's text.
- **Network etiquette.** The scripts send a generic User-Agent and no personal details. Keep
  their request delays when changing them.
