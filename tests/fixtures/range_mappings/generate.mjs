// Generates the range mappings interoperability fixtures in this directory.
//
// Usage: node tests/fixtures/range_mappings/generate.mjs <deps-dir>
//
// `<deps-dir>` is a directory with these packages installed, for example by
// `npm i --prefix <deps-dir> magic-string@1.5.2 @jridgewell/sourcemap-codec@1.6.0 oxc-minify@0.163.0`.
//
// * `magic_string/`: `input.mjs` edited as a typical Vite or Rollup plugin would (banner, `define`
//   replacement, import rewriting, removed debug lines, a moved block, an HMR footer), with the
//   source map of `output.mjs` in each magic-string `hires` mode: `output.range.map`
//   (`"experimental-range"`, with `rangeMappings`), `output.hires.map` (`true`, a mapping per
//   character, which the tests use as the ground truth), `output.boundary.map` and
//   `output.lowres.map` (`false`). `minified.mjs` and `minified.map` are `output.mjs` minified by
//   oxc-minify, to compose with the maps above.
// * `codec.json`: `mappings` and `rangeMappings` encoded by `@jridgewell/sourcemap-codec`, with
//   the range mappings each case marks.

import { readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const depsDir = process.argv[2];
if (!depsDir) {
  throw new Error('usage: node generate.mjs <deps-dir>');
}
const require = createRequire(join(resolve(depsDir), 'package.json'));
const load = async (name) => import(pathToFileURL(require.resolve(name)).href);

const { default: MagicString } = await load('magic-string');
// The UMD build that `require` resolves to is imported as a default export.
const codecModule = await load('@jridgewell/sourcemap-codec');
const codec = codecModule.encode ? codecModule : codecModule.default;
const { minifySync } = await load('oxc-minify');

const here = dirname(fileURLToPath(import.meta.url));

// ---------- magic_string ----------

const dir = join(here, 'magic_string');
const input = readFileSync(join(dir, 'input.mjs'), 'utf8');

function edit() {
  const s = new MagicString(input);
  s.prepend('/*! counter v1.0.0 | MIT */\n');
  for (const match of input.matchAll(/process\.env\.NODE_ENV/g)) {
    s.overwrite(match.index, match.index + match[0].length, '"production"');
  }
  for (const match of input.matchAll(/'\.\/(\w+)'/g)) {
    s.overwrite(match.index, match.index + match[0].length, `'/src/${match[1]}.js?v=1a2b3c'`);
  }
  for (const match of input.matchAll(/^ *console\.debug\(.*\);\n/gm)) {
    s.remove(match.index, match.index + match[0].length);
  }
  const helper = input.indexOf('function legacyHelper');
  const helperEnd = input.indexOf('}\n\n', input.indexOf('return value * 2;')) + 3;
  s.move(helper, helperEnd, input.length);
  s.append('\nif (import.meta.hot) import.meta.hot.accept();\n');
  return s;
}

const s = edit();
const output = s.toString();
writeFileSync(join(dir, 'output.mjs'), output);
for (
  const [name, hires] of [
    ['range', 'experimental-range'],
    ['hires', true],
    ['boundary', 'boundary'],
    ['lowres', false],
  ]
) {
  const map = edit().generateMap({ hires, source: 'input.mjs', file: 'output.mjs', includeContent: true });
  writeFileSync(join(dir, `output.${name}.map`), map.toString());
}

const minified = minifySync('output.mjs', output, { sourcemap: true });
writeFileSync(join(dir, 'minified.mjs'), minified.code);
writeFileSync(join(dir, 'minified.map'), JSON.stringify({ ...minified.map, file: 'minified.mjs' }));

// ---------- codec.json ----------

// A deterministic pseudo-random sequence (mulberry32).
function random(seed) {
  return () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** Lines of `[column, 0, line, column]` segments, `counts[i]` on line `i`. */
function segments(counts) {
  let column = 0;
  return counts.map((count, line) => Array.from({ length: count }, (_, i) => [i * 2, 0, line, column += 2]));
}

const cases = [];
function addCase(name, decoded, indices) {
  cases.push({
    name,
    mappings: codec.encode(decoded),
    rangeMappings: codec.encodeRangeMappings(indices),
    // [line, index] of each range mapping.
    ranges: indices.flatMap((line, i) => line.map((index) => [i, index])),
  });
}

addCase('first mapping', segments([1]), [[0]]);
addCase('later lines', segments([2, 0, 3, 1]), [[1], [], [0, 2]]);
addCase('trailing lines without ranges', segments([2, 2, 2, 2]), [[0], [1], [], []]);
// 31 fits in one digit, 32 is the first value with a continuation digit.
addCase('continuation digits', segments([1100]), [[0, 31, 63, 64, 1023, 1024, 1099]]);
const next = random(42);
const counts = Array.from({ length: 40 }, () => Math.floor(next() * 12));
addCase(
  'random',
  segments(counts),
  counts.map((count) => Array.from({ length: count }, (_, i) => i).filter(() => next() < 0.3)),
);

writeFileSync(join(here, 'codec.json'), JSON.stringify(cases, null, 2) + '\n');
