#!/usr/bin/env node
// Clips Kitty: the language names the editor lists (PATCHES.md, section 13).
//
// Writes src/crates/concat/language-names.json: every language the editor
// lists (its 26 interface locales and the transcriber's 100 languages),
// named in each interface language and in its own. The names are CLDR's,
// read through Node's Intl.DisplayNames; none is typed or translated by
// hand. A list shows "Shown (Own)": the name in the interface's language,
// then the language's own name, so a person who switched by mistake can
// still find their own (language_names.rs).
//
//   node scripts/language-names.mjs           writes the file
//   node scripts/language-names.mjs --check   exits 1 if it is stale
//
// The names depend on the CLDR in the Node that runs this, so CI runs the
// check on the Node recorded in the file (`node`). Moving to another Node
// is rerunning this script with it and committing the file it writes.
//
// No packages: Node 22 or later.

import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const crate = join(root, "src", "crates", "concat");
const out = join(crate, "language-names.json");

// The interface locales: one file each in locales/.
const uiCodes = readdirSync(join(crate, "locales"))
  .filter((name) => name.endsWith(".json"))
  .map((name) => name.slice(0, -".json".length))
  .sort();

// The transcriber's languages, with the own names upstream wrote for them:
// the fallback for the few languages CLDR has no data of their own for.
const transcribe = readFileSync(
  join(root, "src", "crates", "concat-speech", "src", "transcribe.rs"),
  "utf8",
);
const block = transcribe.match(/pub const LANGUAGES: &\[\(&str, &str\)\] = &\[([\s\S]*?)\];/);
if (!block) throw new Error("LANGUAGES not found in transcribe.rs");
const whisper = [...block[1].matchAll(/\("([^"]+)",\s*"([^"]+)"\)/g)].map((m) => [m[1], m[2]]);
if (whisper.length < 90) throw new Error(`only ${whisper.length} languages read from transcribe.rs`);

// A locale file's `_` name: the fallback own name for an interface locale.
const fileNames = Object.fromEntries(
  uiCodes.map((code) => {
    const text = JSON.parse(readFileSync(join(crate, "locales", `${code}.json`), "utf8"));
    return [code, text?._?.name ?? ""];
  }),
);
const fallbackOwn = { ...Object.fromEntries(whisper), ...fileNames };

// The language a code is named as, where CLDR needs it: the editor's
// zh-TW is Traditional Chinese (not "Chinese (Taiwan)"), its pt-BR the
// one Portuguese, and whisper's jw is Javanese's BCP 47 jv.
const NAMED_AS = { "zh-TW": "zh-Hant", "pt-BR": "pt", jw: "jv" };
// The locale a language's own name is written in.
const OWN_LOCALE = { jw: "jv" };

const codes = [...new Set([...uiCodes, ...whisper.map(([code]) => code)])].sort();

function displayNames(locale) {
  return new Intl.DisplayNames([locale], { type: "language", fallback: "none" });
}

// Lists start a name with a capital: CLDR writes "chino", "français" for
// the middle of a sentence, and its uiListOrMenu context capitalises the
// first word. The first code point, in that name's own locale.
function capitalise(name, locale) {
  if (!name) return name;
  const [first, ...rest] = [...name.normalize("NFC")];
  return first.toLocaleUpperCase(locale) + rest.join("");
}

const own = {};
for (const code of codes) {
  const locale = OWN_LOCALE[code] ?? code;
  let name;
  // A locale CLDR has no data for names itself in the root's words (often
  // English): not its own name, so it is not asked.
  if (Intl.DisplayNames.supportedLocalesOf([locale]).length > 0) {
    name = displayNames(locale).of(NAMED_AS[code] ?? code);
  }
  name = name ? capitalise(name, locale) : fallbackOwn[code];
  if (!name) throw new Error(`no own name for ${code}`);
  own[code] = name;
}

const shown = {};
const order = {};
for (const ui of uiCodes) {
  if (Intl.DisplayNames.supportedLocalesOf([ui]).length === 0) {
    throw new Error(`CLDR has no names in ${ui}`);
  }
  const names = displayNames(ui);
  const row = {};
  for (const code of codes) {
    const name = names.of(NAMED_AS[code] ?? code);
    if (!name) throw new Error(`CLDR has no name for ${code} in ${ui}`);
    row[code] = capitalise(name, ui);
  }
  shown[ui] = row;
  const collator = new Intl.Collator([ui]);
  order[ui] = [...codes].sort(
    (a, b) => collator.compare(row[a], row[b]) || (a < b ? -1 : a > b ? 1 : 0),
  );
}

// Keys sorted at every level: the file is the same bytes on every run.
function sorted(value) {
  if (Array.isArray(value)) return value.map(sorted);
  if (value && typeof value === "object") {
    return Object.fromEntries(
      Object.keys(value)
        .sort()
        .map((key) => [key, sorted(value[key])]),
    );
  }
  return value;
}

const table = sorted({
  generator: "scripts/language-names.mjs",
  node: process.versions.node,
  icu: process.versions.icu,
  cldr: process.versions.cldr,
  own,
  shown,
  order,
});
const text = JSON.stringify(table, null, 2) + "\n";

if (process.argv.includes("--check")) {
  let held = "";
  try {
    // A Windows checkout may hold the file with CRLF endings.
    held = readFileSync(out, "utf8").replace(/\r\n/g, "\n");
  } catch {
    console.error(`${out} is missing: run node scripts/language-names.mjs`);
    process.exit(1);
  }
  if (held === text) {
    console.log(`language-names.json is current (${codes.length} languages x ${uiCodes.length} locales)`);
    process.exit(0);
  }
  const was = held.split("\n");
  const now = text.split("\n");
  let shownLines = 0;
  for (let i = 0; i < Math.max(was.length, now.length) && shownLines < 8; i++) {
    if (was[i] !== now[i]) {
      console.error(`line ${i + 1}: file ${JSON.stringify(was[i])}, CLDR ${JSON.stringify(now[i])}`);
      shownLines++;
    }
  }
  console.error(
    "language-names.json differs from this Node's CLDR: rerun node scripts/language-names.mjs on the Node it records, or on a new one and commit the file.",
  );
  process.exit(1);
}

writeFileSync(out, text, "utf8");
console.log(`wrote ${out}: ${codes.length} languages x ${uiCodes.length} locales`);
