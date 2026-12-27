#!/usr/bin/env node
// Snapshots only restore when the UI (ghostty-web) and server (ghostty-vt-sys)
// run the same libghostty-vt version. Fail if they drift apart.
import { readFileSync } from "node:fs";

const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
const match = (path, re) => {
  const found = read(path).match(re);
  if (!found) throw new Error(`no libghostty-vt version found in ${path}`);
  return found[1];
};

const versions = {
  "vendor/ghostty-web/package.json": JSON.parse(read("vendor/ghostty-web/package.json")).ghostty?.libghosttyVt,
  "src/utils/Terminal.ts": match("src/utils/Terminal.ts", /GHOSTTY_VT_VERSION\s*=\s*["']([^"']+)["']/),
  "crates/ghostty-vt-sys/build.rs": match("crates/ghostty-vt-sys/build.rs", /pub const VERSION: &str = "([^"]+)"/),
};

const distinct = new Set(Object.values(versions));
for (const [file, version] of Object.entries(versions)) console.log(`${version ?? "missing"}\t${file}`);
if (distinct.size !== 1 || distinct.has(undefined)) {
  console.error("libghostty-vt versions differ; bump them together.");
  process.exit(1);
}
