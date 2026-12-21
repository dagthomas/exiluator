# ![Exiluator](./rust/assets/exiluator.png) Exiluator

A Path of Exile 2 overlay for price checking and crafting. It's a fork of
[Exiled Exchange 2](https://github.com/Kvan7/Exiled-Exchange-2) (itself a fork of
[Awakened PoE Trade](https://github.com/SnosMe/awakened-poe-trade)). The Electron main process
is replaced by a Rust app, with native price and craft windows.

- **Download for Windows** (free), either way:
  - [Microsoft Store](https://apps.microsoft.com/detail/9PB0MV2G4DDR): signed by Microsoft and
    updated through the Store.
  - [exiluator.exe](https://github.com/dagthomas/exiluator/releases/latest/download/exiluator.exe):
    gets new versions first, and updates itself.
- **Craft check in the browser:** [poe.dagthom.as](https://poe.dagthom.as)

## What it does

- **Price check** (Ctrl+D): the hovered item's price from the official trade site, in a native
  window you can pin, move and make see-through. Click a modifier to switch it on or off in
  the search; click a value to use it as the minimum.
- **Craft check** (Ctrl+Alt+V): what every currency would do to the hovered item, with the
  odds of each modifier from real spawn weights:
  - every orb at each grade (Greater, Perfect), essences (all tiers), omens, abyssal bones,
    reforging (Crimson Iron, Sanguar Resin…), the Orb of Chance and its uniques;
  - quality currencies, catalysts, fluxes, sockets, runes, soul cores and idols;
  - each modifier's tiers with the chance of each one;
  - **targets**: mark the modifiers you want, and it shows the chance per use and roughly how
    many uses that takes.
- **Craft check in the browser** (Ctrl+Alt+B): the same craft check on
  [poe.dagthom.as](https://poe.dagthom.as), in a link you can share. The item travels in the
  link after `#`, so the server never sees it. You can also paste an item there.
- Everything else from Exiled Exchange 2: item info, map checks, stash search, chat commands
  (`/hideout` on F5)…

The default hotkeys are listed in Settings → Hotkeys, where you can change them.

## Install

**From the Microsoft Store:** get it from the
[Store page](https://apps.microsoft.com/detail/9PB0MV2G4DDR), or run
`winget install --id 9PB0MV2G4DDR --source msstore`. New versions come through the Store, usually
some days after they're out here, because Microsoft reviews each one.

**As a plain exe:**

1. Download [exiluator.exe](https://github.com/dagthomas/exiluator/releases/latest/download/exiluator.exe)
   and put it in a folder of its own.
2. Run it.
3. Updates come by themselves: the app checks a little after starting and then every six
   hours. When one is in place, the tray menu shows "Restart to update".

   These updates are signed: the app only takes an exe signed with the project's release key.

Either way, Exiluator sits in the tray. Press Shift+Space in game for the overlay and its
settings.

## Building

You need Rust (the version is pinned in `rust-toolchain.toml`), Node.js and Windows.

```
cd renderer && npm ci && npx vite build     # the web UI, embedded in the exe
cd rust/app && cargo build --release        # rust/app/target/release/poepricecheck.exe
```

| Folder | What |
|---|---|
| `rust/app` | The app: tray, overlay window (WebView2), hotkeys, clipboard, the local server, the updater |
| `rust/price-ui` | The native price and craft windows (GPUI), run from the same exe |
| `rust/craft` | The crafting rules and odds |
| `rust/craft-web` | The craft check compiled to WebAssembly, and the page at poe.dagthom.as |
| `renderer` | The overlay's web UI (Vue), from Exiled Exchange 2 |
| `rust/tools/release.mjs` | Releases: builds, signs and publishes an update |

[CLAUDE.md](CLAUDE.md) explains how to update the game data and icons after a patch, how to
release, and how the site is deployed.

## Data and credits

- Item data from [Exiled Exchange 2](https://github.com/Kvan7/Exiled-Exchange-2), modifier
  data from [RePoE](https://repoe-fork.github.io/poe2/), spawn weights from
  [poe2db](https://poe2db.tw).
- Game icons are the art of Grinding Gear Games. This project is not affiliated with or
  endorsed by Grinding Gear Games.
- Fonts: Archivo Black, Instrument Serif and Space Mono (SIL Open Font License).

## Privacy

No accounts, analytics or tracking: see the [privacy policy](https://poe.dagthom.as/privacy.html)
([source](rust/craft-web/web/privacy.html)).

## License

MIT, as the projects it comes from: see [LICENSE](LICENSE).
