// Bundles logic.ts with the original sources into dist/logic.mjs, for `rust-anything
// record --module` and the fixture generator. Run: node rust-harness/build.mjs
import { build } from "esbuild";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const src = path.join(here, "../src");
const stub = (name) => path.join(here, "stubs", name);

await build({
  entryPoints: [path.join(here, "logic.ts")],
  outfile: path.join(here, "dist/logic.mjs"),
  bundle: true,
  format: "esm",
  platform: "node",
  target: "node22",
  logLevel: "warning",
  banner: {
    js: "import { createRequire as __createRequire } from \"node:module\"; const require = __createRequire(import.meta.url);",
  },
  define: {
    "import.meta.env.BASE_URL": '"/"',
    "import.meta.vitest": "undefined",
    __HARNESS_ROOT__: JSON.stringify(here),
  },
  plugins: [
    {
      name: "harness-aliases",
      setup(b) {
        const stubs = {
          "@/web/Config": stub("config.ts"),
          "@/web/background/IPC": stub("ipc.ts"),
          "@/web/background/Prices": stub("prices.ts"),
          "@/assets/client-string-loader": stub("client-strings.ts"),
        };
        b.onResolve({ filter: /^@\// }, (args) =>
          stubs[args.path]
            ? { path: stubs[args.path] }
            : b.resolve("./" + args.path.slice(2), {
                resolveDir: src,
                kind: args.kind,
              }),
        );
        b.onResolve({ filter: /client-string-loader$/ }, () => ({
          path: stub("client-strings.ts"),
        }));
      },
    },
  ],
});
console.log("built dist/logic.mjs");
