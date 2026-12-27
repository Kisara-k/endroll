// The folder a browser loads unpacked. `--out <dir>` builds elsewhere, `--test <host> <ms>` with
// another host name and a shorter lifting delay, for `scripts/extension-check.mjs`.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join, resolve } from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const here = fileURLToPath(new URL(".", import.meta.url));
const arg = (name, count = 1) => {
  const at = process.argv.indexOf(name);
  return at < 0 ? null : process.argv.slice(at + 1, at + 1 + count);
};
const out = resolve(arg("--out")?.[0] ?? join(here, "dist"));
const test = arg("--test", 2);

rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
const tsc = createRequire(import.meta.url).resolve("typescript/package.json");
execFileSync(process.execPath, [join(tsc, "..", "bin", "tsc"), "-p", join(here, "tsconfig.build.json"), "--outDir", out], {
  stdio: "inherit",
});
for (const [from, to] of [["manifest.json"], ["src/blocked.html", "blocked.html"], ["src/blocked.css", "blocked.css"]]) {
  copyFileSync(join(here, from), join(out, to ?? from));
}
if (test) {
  writeFileSync(
    join(out, "config.js"),
    `export const HOST_NAME = ${JSON.stringify(test[0])};\nexport const LIFT_AFTER_MS = ${Number(test[1])};\n`,
  );
}
