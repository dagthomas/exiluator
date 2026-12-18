// Stand-in for "@/web/background/IPC": trade data comes from the files the original's
// own tests use, everything else is inert.
import fs from "node:fs";
import path from "node:path";
import { harnessRoot } from "./paths";

export const Host = {
  async proxy(url: string) {
    if (
      url.endsWith("api/trade2/data/stats") ||
      url.endsWith("api/trade2/data/items")
    ) {
      const file = path.join(harnessRoot, "../specs/data", `${url.slice(-5)}.json`);
      const data = fs.readFileSync(file, "utf8");
      return {
        ok: true,
        status: 200,
        json: async () => JSON.parse(data),
        text: async () => data,
      };
    }
    throw new Error(`harness: no network (${url})`);
  },
  onEvent: () => new AbortController(),
  sendEvent: () => {},
  getConfig: async () => null,
  logs: { value: "" },
  version: { value: "0.0.0" },
  updateInfo: { value: { state: "initial" } },
  isElectron: true,
};
