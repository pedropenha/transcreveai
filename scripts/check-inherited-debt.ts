#!/usr/bin/env bun
/**
 * Inherited-debt ratchet (T-002 / ADR-0001 "Fins de linha e catraca para T-002").
 *
 * Counts the debt inventory of the code inherited from Handy and fails if any
 * metric grows past its ceiling. Ratchet values are constants here — raising
 * them means editing this file in a reviewed PR, never a silent drift.
 *
 * What is measured (T-132, ADR-0001 § "Catraca revista na T-132"):
 *   - Rust files whose production code passes 800 lines. Inline tests do not
 *     count: the rules allow long test code, and counting it made adding a
 *     test look like debt.
 *   - unwrap()/expect() in production code.
 *   - `unsafe` blocks and impls without a SAFETY note. The total only grows
 *     with each native feature; what must not grow is what nobody explained.
 *
 * "Production code" mirrors the baseline measurement (`cargo clippy` without
 * `--tests`): inline `#[cfg(test)]` items are left out and files reachable only
 * through a `#[cfg(test)] mod x;` declaration are skipped entirely. Comments
 * and the content of strings are never counted.
 *
 * Usage: bun scripts/check-inherited-debt.ts
 * Exit:  0 when all metrics are within their ceiling, 1 otherwise.
 */

import { readdirSync, readFileSync, statSync } from "node:fs";
import { basename, dirname, join } from "node:path";

const SRC_ROOT = "src-tauri/src";

// Ratchet ceilings. They only move down; ADR-0001 keeps their history.
const MAX_FILES_OVER_800_LINES = 11;
const MAX_PROD_UNWRAP_EXPECT = 151;
const MAX_UNDOCUMENTED_UNSAFE = 0;
const FILE_LINE_LIMIT = 800;
/** How far above an `unsafe` its SAFETY note may start, in lines. */
const NOTE_REACH = 8;

const norm = (p: string): string => p.replace(/\\/g, "/");

function* walk(dir: string): Generator<string> {
  for (const entry of readdirSync(dir)) {
    const path = join(dir, entry);
    if (statSync(path).isDirectory()) {
      yield* walk(path);
    } else if (path.endsWith(".rs")) {
      yield norm(path);
    }
  }
}

/** Directory where the children modules of `file` live (foo.rs -> foo/, mod.rs -> .). */
function moduleDir(file: string): string {
  const dir = dirname(file);
  const name = basename(file, ".rs");
  return name === "mod" || name === "lib" || name === "main"
    ? dir
    : `${dir}/${name}`;
}

/**
 * Mark files that exist only behind `#[cfg(test)] mod x;` (e.g.
 * recorder/tests.rs). Transitive: a test-only file's own `mod` children are
 * test-only as well.
 */
function findTestOnlyFiles(files: string[]): Set<string> {
  const fileSet = new Set(files);
  const testOnly = new Set<string>();
  const cfgModRe =
    /#\s*\[\s*cfg\s*\(([^)]*)\)\s*\]\s*(?:#\s*\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;/g;
  const anyModRe =
    /(?:^|\n)\s*(?:#\s*\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;/g;

  let changed = true;
  while (changed) {
    changed = false;
    for (const file of files) {
      const src = readFileSync(file, "utf8");
      const isTest = testOnly.has(file);
      const re = isTest ? anyModRe : cfgModRe;
      re.lastIndex = 0;
      let m: RegExpExecArray | null;
      while ((m = re.exec(src))) {
        // cfgModRe captures the cfg condition in group 1: only a condition
        // mentioning `test` (cfg(test), cfg(all(test, ...)), ...) hides the
        // module from production builds. Platform cfgs like
        // cfg(target_os = "windows") are production code.
        if (!isTest && !/\btest\b/.test(m[1])) continue;
        const name = m[2] ?? m[1];
        if (!name) continue;
        const dir = moduleDir(file);
        for (const candidate of [
          `${dir}/${name}.rs`,
          `${dir}/${name}/mod.rs`,
        ]) {
          if (fileSet.has(candidate) && !testOnly.has(candidate)) {
            testOnly.add(candidate);
            changed = true;
          }
        }
      }
    }
  }
  return testOnly;
}

const blank = (text: string): string => text.replace(/[^\n]/g, "");

/**
 * The source without comments and without the content of strings and chars.
 * Lines keep their numbers, so what is found here can be looked up in the file.
 */
function codeOnly(src: string): string {
  const tokenRe =
    /\/\/[^\n]*|\/\*[\s\S]*?\*\/|\bb?r(#*)"[\s\S]*?"\1|b?"(?:\\[\s\S]|[^"\\])*"|b?'(?:\\[^'\n]+|\\'|[^'\\\n])'/g;
  return src.replace(tokenRe, (token) =>
    token.startsWith("/") ? blank(token) : `""${blank(token)}`,
  );
}

/**
 * Where the `#[cfg(test)]`-gated items are: from the attribute to the end of
 * the item, a `{...}` block (mod/fn/impl) or a `;` statement (mod decl, use,
 * const, static). Expects the output of `codeOnly`: braces inside strings and
 * comments would throw the matching off.
 */
function testItems(code: string): Array<[number, number]> {
  const attrRe = /#\s*\[\s*cfg(?:_attr)?\s*\(([^\]]*)\)\s*\]/g;
  const items: Array<[number, number]> = [];
  let m: RegExpExecArray | null;
  while ((m = attrRe.exec(code))) {
    if (!/\btest\b/.test(m[1])) continue;
    const end = itemEnd(code, attrRe.lastIndex);
    items.push([m.index, end]);
    attrRe.lastIndex = end;
  }
  return items;
}

function itemEnd(code: string, start: number): number {
  let depth = 0;
  for (let p = start; p < code.length; p++) {
    const c = code[p];
    if (c === "#" && depth === 0) {
      // Another attribute (e.g. #[allow]) between the cfg and the item.
      const close = code.indexOf("]", p);
      if (close === -1) return start;
      p = close;
    } else if (c === "{") {
      depth++;
    } else if (c === "}") {
      depth--;
      if (depth === 0) return p + 1;
    } else if (c === ";" && depth === 0) {
      return p + 1;
    }
  }
  return code.length;
}

function replaceTests(code: string, replace: (item: string) => string): string {
  let out = "";
  let last = 0;
  for (const [start, end] of testItems(code)) {
    out += code.slice(last, start) + replace(code.slice(start, end));
    last = end;
  }
  return out + code.slice(last);
}

/** Lines (1-based) of the `unsafe` blocks and impls nobody explained. */
function undocumentedUnsafe(src: string, code: string): number[] {
  const srcLines = src.split("\n");
  return code.split("\n").flatMap((line, index) => {
    if (!/\bunsafe\s*(?:\{|impl\b|$)/.test(line)) return [];
    const around = srcLines.slice(Math.max(0, index - NOTE_REACH), index + 3);
    return /\bSAFETY\b/i.test(around.join("\n")) ? [] : [index + 1];
  });
}

const count = (code: string, re: RegExp): number =>
  (code.match(re) ?? []).length;

const files = [...walk(SRC_ROOT)];
const testOnly = findTestOnlyFiles(files);
const inventory = files
  .filter((file) => !testOnly.has(file))
  .map((file) => {
    const src = readFileSync(file, "utf8").replace(/\r\n/g, "\n");
    const code = codeOnly(src);
    const production = replaceTests(code, () => "");
    return {
      file,
      lines: production.trimEnd().split("\n").length,
      panics: count(production, /\b(?:unwrap|expect)\s*\(/g),
      undocumented: undocumentedUnsafe(src, replaceTests(code, blank)),
    };
  });

const overLimit = inventory
  .filter((entry) => entry.lines > FILE_LINE_LIMIT)
  .sort((a, b) => b.lines - a.lines);
const panicking = inventory
  .filter((entry) => entry.panics > 0)
  .sort((a, b) => b.panics - a.panics);
const unexplained = inventory.filter((entry) => entry.undocumented.length > 0);
const panicTotal = panicking.reduce((sum, entry) => sum + entry.panics, 0);
const unexplainedTotal = unexplained.reduce(
  (sum, entry) => sum + entry.undocumented.length,
  0,
);

console.log("Inherited-debt inventory (production code only):");
console.log(
  `  Rust files over ${FILE_LINE_LIMIT} lines: ${overLimit.length} (ceiling ${MAX_FILES_OVER_800_LINES})`,
);
for (const { lines, file } of overLimit) console.log(`    ${lines}\t${file}`);
console.log(
  `  unwrap() + expect(): ${panicTotal} (ceiling ${MAX_PROD_UNWRAP_EXPECT})`,
);
for (const { panics, file } of panicking) console.log(`    ${panics}\t${file}`);
console.log(
  `  unsafe without a SAFETY note: ${unexplainedTotal} (ceiling ${MAX_UNDOCUMENTED_UNSAFE})`,
);
for (const { undocumented, file } of unexplained)
  console.log(`    ${file}:${undocumented.join(",")}`);
console.log(
  `  test-only files excluded: ${[...testOnly].join(", ") || "none"}`,
);

const measures = [
  [
    `files over ${FILE_LINE_LIMIT} lines`,
    overLimit.length,
    MAX_FILES_OVER_800_LINES,
  ],
  ["production unwrap()/expect()", panicTotal, MAX_PROD_UNWRAP_EXPECT],
  ["unsafe without a SAFETY note", unexplainedTotal, MAX_UNDOCUMENTED_UNSAFE],
] as const;
const regressed = measures.filter(
  ([, measured, ceiling]) => measured > ceiling,
);

if (regressed.length > 0) {
  console.error("\nRatchet regressed:");
  for (const [name, measured, ceiling] of regressed)
    console.error(`  - ${name}: ${measured} > ${ceiling}`);
  console.error(
    "\nNew code must not grow the inherited-debt inventory (ADR-0001). " +
      "Replace panics with error propagation, split files when you touch them, " +
      "and explain new unsafe blocks. Ceilings in this script only move down.",
  );
  process.exit(1);
}
console.log("\nAll inherited-debt ratchets pass.");
