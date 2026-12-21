import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";

const desktop = new URL("../", import.meta.url);
const NOTICES = "../android/app/src/main/assets/third_party_notices.txt";
const read = (path) => readFile(new URL(path, desktop), "utf8");

test("every installed production npm package is listed in the shipped notices", async () => {
  const notices = await read(NOTICES);
  const pending = Object.keys(JSON.parse(await read("package.json")).dependencies);
  const seen = new Set();
  while (pending.length) {
    const name = pending.pop();
    if (seen.has(name)) continue;
    seen.add(name);
    const pkg = JSON.parse(await read(`node_modules/${name}/package.json`));
    assert.ok(notices.includes(`\n* ${name} ${pkg.version} (`), `${name} ${pkg.version} is not listed`);
    pending.push(...Object.keys(pkg.dependencies ?? {}));
  }
  assert.ok(seen.has("scheduler"), "transitive dependencies were followed");
});

test("the desktop package ships the notices and About can show them", async () => {
  const config = JSON.parse(await read("src-tauri/tauri.conf.json"));
  assert.equal(
    config.bundle.resources["../../android/app/src/main/assets/third_party_notices.txt"],
    "licenses/third_party_notices.txt",
  );
  const about = await read("src/SettingsPages.tsx");
  assert.match(about, /third_party_notices\.txt\?raw/);
  assert.match(about, /Open-source licences/);
});
