import path from "node:path";
import { pathToFileURL } from "node:url";
import { harnessRoot } from "./paths";

export async function loadClientStrings(lang: string) {
  const file = path.join(harnessRoot, "../public/data", lang, "client_strings.js");
  return (await import(pathToFileURL(file).href)).default;
}
