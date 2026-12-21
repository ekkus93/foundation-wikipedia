// REM-016.3: accessible names and roles.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";

const dir = new URL("../src/", import.meta.url);
const sources = readdirSync(dir).filter((name) => name.endsWith(".tsx"))
  .map((name) => [name, readFileSync(new URL(name, dir), "utf8")]);

test("no name is put on an element without a role (assistive technology may drop it)", () => {
  for (const [file, text] of sources) {
    for (const [tag] of text.matchAll(/<(div|span|p)\s[^<>]*aria-label=[^<>]*>/g)) {
      assert.match(tag, /\brole=/, `${file}: ${tag}`);
    }
  }
});

test("a citation button's name begins with the words it shows (WCAG 2.5.3)", () => {
  const chat = sources.find(([name]) => name === "ArticleChat.tsx")[1];
  assert.match(chat, /aria-label=\{`\[\$\{number\}\] \$\{passage\.headingPath\.join\(" › "\) \|\| "Introduction"\}: show cited passage/);
});
