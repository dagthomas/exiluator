// Packs the release exe as an MSIX for the Microsoft Store (Partner Center product 9PB0MV2G4DDR).
//
//   node rust/tools/msix.mjs                 # builds the release exe into rust/app/target/store
//   node rust/tools/msix.mjs --no-build      # packs what is already there
//
// Writes rust/app/target/msix/Exiluator-<build>.msix. Upload it in Partner Center under the
// submission's Packages; the Store signs it. The package is not signed here, so it can't be
// installed locally by double-clicking (that needs the Store's signature or a test certificate).
// A copy installed from the Store doesn't update itself (update::from_store): the Store updates it.
//
// Needs the Windows SDK (makeappx.exe). Package identity comes from Partner Center
// (Product management > Product identity).

import { copyFileSync, cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const IDENTITY = {
  name: "dagthomas.Exiluator",
  publisher: "CN=97F763D5-A660-4A4B-9E61-E6A1B6688470",
  publisherDisplayName: "dagthomas",
};

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const app = join(root, "rust", "app");
// A target folder of its own, so a copy running from target/release doesn't block the build.
const targetDir = join(app, "target", "store");
const exe = join(targetDir, "release", "poepricecheck.exe");
const build = Number(readFileSync(join(app, "BUILD"), "utf8").trim());
if (!process.argv.includes("--no-build")) {
  execFileSync("cargo", ["build", "--release", "--target-dir", targetDir], { cwd: app, stdio: "inherit" });
}
if (!existsSync(exe)) throw new Error(`no release exe at ${exe}`);

// The Store wants the last part of the version to be 0.
const version = `1.0.${build}.0`;

function makeappx() {
  const kits = "C:/Program Files (x86)/Windows Kits/10/bin";
  const versions = readdirSync(kits).filter((v) => /^10\./.test(v)).sort().reverse();
  for (const v of versions) {
    const p = join(kits, v, "x64", "makeappx.exe");
    if (existsSync(p)) return p;
  }
  throw new Error("makeappx.exe not found: install the Windows SDK");
}

const out = join(app, "target", "msix");
const layout = join(out, "layout");
rmSync(layout, { recursive: true, force: true });
mkdirSync(join(layout, "Assets"), { recursive: true });
copyFileSync(exe, join(layout, "Exiluator.exe"));
cpSync(join(root, "rust", "assets", "msix"), join(layout, "Assets"), { recursive: true });

writeFileSync(join(layout, "AppxManifest.xml"), `<?xml version="1.0" encoding="utf-8"?>
<Package
  xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
  xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
  xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
  IgnorableNamespaces="uap rescap">
  <Identity Name="${IDENTITY.name}" Publisher="${IDENTITY.publisher}" Version="${version}" ProcessorArchitecture="x64" />
  <Properties>
    <DisplayName>Exiluator</DisplayName>
    <PublisherDisplayName>${IDENTITY.publisherDisplayName}</PublisherDisplayName>
    <Logo>Assets\\StoreLogo.png</Logo>
    <Description>Price check and craft check overlay for Path of Exile 2.</Description>
  </Properties>
  <Dependencies>
    <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.17763.0" MaxVersionTested="10.0.26100.0" />
  </Dependencies>
  <Resources>
    <Resource Language="en-us" />
  </Resources>
  <Applications>
    <Application Id="Exiluator" Executable="Exiluator.exe" EntryPoint="Windows.FullTrustApplication">
      <uap:VisualElements
        DisplayName="Exiluator"
        Description="Price check and craft check overlay for Path of Exile 2"
        BackgroundColor="transparent"
        Square150x150Logo="Assets\\Square150x150Logo.png"
        Square44x44Logo="Assets\\Square44x44Logo.png">
        <uap:DefaultTile Wide310x150Logo="Assets\\Wide310x150Logo.png" />
      </uap:VisualElements>
    </Application>
  </Applications>
  <Capabilities>
    <Capability Name="internetClient" />
    <rescap:Capability Name="runFullTrust" />
  </Capabilities>
</Package>
`);

const msix = join(out, `Exiluator-${build}.msix`);
rmSync(msix, { force: true });
execFileSync(makeappx(), ["pack", "/d", layout, "/p", msix, "/o"], { stdio: ["ignore", "ignore", "inherit"] });
console.log(`${msix} (version ${version})`);
