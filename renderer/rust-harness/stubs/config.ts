// Stand-in for "@/web/Config" in the recording harness: the logic reads its settings
// from here, and the harness sets them explicitly before each call.
/* eslint-disable @typescript-eslint/no-explicit-any */
export function defaultHarnessConfig(): any {
  return {
    language: process.env.POE_LANG ?? "en",
    realm: "pc-ggg",
    preferredTradeSite: "default",
    widgets: [
      {
        wmId: 2,
        wmType: "price-check",
        savedAugments: {},
        searchStatRange: 10,
        apiLatencySeconds: 2,
      },
    ],
  };
}

let current: any = defaultHarnessConfig();

export function setHarnessConfig(config: any) {
  current = config;
}

export function AppConfig(type?: string): any {
  if (!type) return current;
  return current.widgets.find((w: any) => w.wmType === type);
}

export function poeWebApi(): string {
  return "www.pathofexile.com";
}

export const TipsFrequency = { Always: 1 };
