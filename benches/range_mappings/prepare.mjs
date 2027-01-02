// Prepares the inputs of `cargo run --release --example range_mappings` and reports the size of
// each source map.
//
// Usage: node benches/range_mappings/prepare.mjs <deps-dir> <input> <out-dir> [trace-mapping.mjs]
//
// `<deps-dir>` is a directory with these packages installed, for example by
// `npm i --prefix <deps-dir> magic-string@1.5.2 oxc-parser@0.163.0 oxc-transform@0.163.0 oxc-minify@0.163.0`.
//
// For each scenario, writes to `<out-dir>/<scenario>/`:
//
// * `output.js` and its magic-string source maps `output.<mode>.map`, one per `hires` mode:
//   `lowres` (`false`), `boundary`, `hires` (`true`, a mapping per character) and `range`
//   (`"experimental-range"`, which adds `rangeMappings`).
// * `minified.map`: `output.js` minified by oxc-minify, when `output.js` parses as JavaScript.
// * `trace-mapping.json`: when `[trace-mapping.mjs]` is given (a build of `@jridgewell/trace-mapping`
//   with range mapping support), the original positions it finds in `output.range.map` at sampled
//   generated positions, as `[line, column, sourceLine | null, sourceColumn | null]`.
//
// The scenarios:
//
// * `plugin-edits`: `<input>` (compiled to JavaScript by oxc-transform when it is TypeScript), edited as a typical
//   Vite or Rollup plugin would: a banner, rewritten import specifiers, `process.env.NODE_ENV`
//   replaced, `console.*` calls removed and an HMR footer.
// * `strip-types`: a TypeScript `<input>` with its TypeScript syntax removed, the motivating example of the
//   Range Mappings proposal.

import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { brotliCompressSync, constants, gzipSync } from 'node:zlib';

const [depsDir, inputPath, outDir, traceMappingPath] = process.argv.slice(2);
if (!outDir) {
  throw new Error('usage: node prepare.mjs <deps-dir> <input> <out-dir> [trace-mapping.mjs]');
}
const require = createRequire(join(resolve(depsDir), 'package.json'));
const load = async (name) => import(pathToFileURL(require.resolve(name)).href);

const { default: MagicString } = await load('magic-string');
const { parseSync } = await load('oxc-parser');
const { transformSync } = await load('oxc-transform');
const { minifySync } = await load('oxc-minify');
const traceMapping = traceMappingPath ? await import(pathToFileURL(resolve(traceMappingPath)).href) : null;

const source = readFileSync(inputPath, 'utf8');
const filename = inputPath.split('/').pop();

// ---------- scenarios ----------

const isTypeScript = /\.tsx?$/.test(filename);

function pluginEdits() {
  let js = source;
  if (isTypeScript) {
    const result = transformSync(filename, source, { jsx: 'preserve' });
    if (result.errors.length > 0) {
      console.error(`plugin-edits: oxc-transform reports ${result.errors.length} errors, skipped`);
      return null;
    }
    js = result.code;
  }
  const name = filename.replace(/\.tsx?$/, '.jsx');
  const edit = (s) => {
    // After a hashbang, which must come first.
    const hashbang = js.startsWith('#!') ? js.indexOf('\n') + 1 : 0;
    s.appendLeft(hashbang, '/*! bundled by a plugin | MIT */\n');
    // Specifiers of `import ... from` and `export ... from` statements, `import()` and `require()`.
    const specifiers = /(^(?:import|export)\b[^\n]*?\bfrom\s*|\bimport\(\s*|\brequire\(\s*)(['"])([^'"\n]+)\2/gm;
    for (const match of js.matchAll(specifiers)) {
      const start = match.index + match[1].length;
      s.overwrite(start, start + match[3].length + 2, `"/@id/${match[3]}?v=1a2b3c"`);
    }
    for (const match of js.matchAll(/process\.env\.NODE_ENV/g)) {
      // Not `"production"`, which would let the minifier remove the development code of React.
      s.overwrite(match.index, match.index + match[0].length, '"development"');
    }
    for (const match of js.matchAll(/^[ \t]*console\.(log|debug)\([^\n]*\);?\n/gm)) {
      s.remove(match.index, match.index + match[0].length);
    }
    s.append('\nif (import.meta.hot) import.meta.hot.accept();\n');
  };
  return { name, code: js, edit };
}

function stripTypes() {
  if (!isTypeScript) return null;
  const { program, errors } = parseSync(filename, source, { lang: 'tsx', astType: 'ts', range: false });
  if (errors.length > 0) throw new Error(`${filename}: ${errors.length} parse errors`);
  const removals = [];
  const remove = (start, end) => end > start && removals.push([start, end]);
  const walk = (node, parent) => {
    if (Array.isArray(node)) {
      for (const child of node) walk(child, parent);
      return;
    }
    if (node === null || typeof node !== 'object') return;
    switch (node.type) {
      case 'TSTypeAnnotation':
      case 'TSTypeParameterDeclaration':
      case 'TSTypeParameterInstantiation':
      case 'TSInterfaceDeclaration':
      case 'TSTypeAliasDeclaration':
      case 'TSDeclareFunction':
      case 'TSIndexSignature':
        return remove(node.start, node.end);
      case 'TSModuleDeclaration':
        if (node.declare || node.kind === 'global') return remove(node.start, node.end);
        break;
      case 'TSParameterProperty':
        // `private readonly x` becomes `x`.
        remove(node.start, node.parameter.start);
        return walk(node.parameter, node);
      case 'PropertyDefinition':
      case 'MethodDefinition':
      case 'TSAbstractPropertyDefinition':
      case 'TSAbstractMethodDefinition':
        if (node.declare || node.type.startsWith('TSAbstract')) return remove(node.start, node.end);
        removeModifiers(node.start, node.key.start);
        break;
      case 'ClassDeclaration':
      case 'ClassExpression':
        if (node.abstract) removeModifiers(node.start, (node.id ?? node.body).start);
        if (node.implements?.length > 0) {
          const start = source.lastIndexOf('implements', node.implements[0].start);
          remove(start, node.implements.at(-1).end);
        }
        break;
      case 'TSAsExpression':
      case 'TSSatisfiesExpression':
      case 'TSNonNullExpression':
        // Keep the expression, remove ` as T`, ` satisfies T` or `!`.
        walk(node.expression, node);
        return remove(node.expression.end, node.end);
      case 'ImportDeclaration':
      case 'ExportNamedDeclaration':
        if (node.importKind === 'type' || node.exportKind === 'type') {
          return remove(node.start, node.end);
        }
        break;
      case 'ImportSpecifier':
      case 'ExportSpecifier':
        if (node.importKind === 'type' || node.exportKind === 'type') {
          // Remove the specifier with its trailing comma.
          const end = source.slice(node.end).match(/^\s*,?/)[0].length + node.end;
          return remove(node.start, end);
        }
        break;
    }
    // `a?: T` parameters and class members: remove the `?`.
    if (node.optional) {
      let at = -1;
      if (['Identifier', 'ObjectPattern', 'ArrayPattern'].includes(node.type)) {
        // The node ends after the type annotation, and the `?` is right before that.
        at = source.lastIndexOf('?', (node.typeAnnotation?.start ?? node.end) - 1);
      } else if (node.type === 'PropertyDefinition' || node.type === 'MethodDefinition') {
        at = source.indexOf('?', node.key.end);
      }
      if (at >= node.start && at < node.end) remove(at, at + 1);
    }
    for (const key in node) {
      if (key !== 'type' && key !== 'start' && key !== 'end') walk(node[key], node);
    }
  };
  // Remove the TypeScript modifiers between `start` and `end`.
  function removeModifiers(start, end) {
    const text = source.slice(start, end);
    for (const match of text.matchAll(/\b(readonly|private|public|protected|abstract|override|declare)\s+/g)) {
      remove(start + match.index, start + match.index + match[0].length);
    }
  }
  walk(program.body, program);
  // Drop removals nested in an earlier one.
  removals.sort((a, b) => a[0] - b[0] || b[1] - a[1]);
  const disjoint = [];
  for (const removal of removals) {
    if (disjoint.length === 0 || removal[0] >= disjoint.at(-1)[1]) disjoint.push(removal);
  }
  const name = filename.replace(/\.tsx?$/, '.jsx');
  return { name, code: source, edit: (s) => disjoint.forEach(([start, end]) => s.remove(start, end)) };
}

// ---------- maps and sizes ----------

const modes = [
  ['lowres', false],
  ['boundary', 'boundary'],
  ['hires', true],
  ['range', 'experimental-range'],
];

const kib = (bytes) => `${(bytes / 1024).toFixed(1)} KiB`;
const rows = [];

for (const [scenario, make] of [['plugin-edits', pluginEdits], ['strip-types', stripTypes]]) {
  const dir = join(outDir, scenario);
  // Not every run writes every file, so remove those of an earlier run first: `range_mappings`
  // would measure them together with the new ones.
  const outputs = ['output.js', ...modes.map(([mode]) => `output.${mode}.map`), 'minified.map', 'trace-mapping.json'];
  for (const file of outputs) rmSync(join(dir, file), { force: true });
  const made = make();
  if (made === null) continue;
  const { name, code, edit } = made;
  mkdirSync(dir, { recursive: true });

  let output;
  for (const [mode, hires] of modes) {
    const s = new MagicString(code);
    edit(s);
    output ??= s.toString();
    const map = s.generateMap({ hires, source: name, file: 'output.js', includeContent: true });
    const json = map.toString();
    writeFileSync(join(dir, `output.${mode}.map`), json);
    // Sizes leave out `sourcesContent`, which is the same in every mode.
    const { sourcesContent: _, ...withoutContent } = JSON.parse(json);
    const bytes = Buffer.from(JSON.stringify(withoutContent));
    rows.push({
      scenario,
      mode,
      segments: map.mappings.split(/[;,]/).filter(Boolean).length,
      mappings: map.mappings.length,
      rangeMappings: map.rangeMappings?.length ?? 0,
      json: bytes.length,
      gzip: gzipSync(bytes, { level: 9 }).length,
      brotli: brotliCompressSync(bytes, { params: { [constants.BROTLI_PARAM_QUALITY]: 11 } }).length,
    });
  }
  writeFileSync(join(dir, 'output.js'), output);

  const parsed = parseSync('output.jsx', output, { lang: 'jsx' });
  if (parsed.errors.length === 0) {
    const minified = minifySync('output.jsx', output, { sourcemap: true });
    writeFileSync(join(dir, 'minified.map'), JSON.stringify(minified.map));
  } else {
    console.error(`${scenario}: output.js has ${parsed.errors.length} parse errors, not minified`);
  }

  if (traceMapping) {
    const map = new traceMapping.TraceMap(readFileSync(join(dir, 'output.range.map'), 'utf8'));
    const lines = output.split('\n');
    let seed = 1;
    const next = () => (seed = (Math.imul(seed, 1103515245) + 12345) >>> 0) / 4294967296;
    const lookups = [];
    for (let i = 0; i < 20000; i++) {
      const line = Math.floor(next() * lines.length);
      const column = Math.floor(next() * (lines[line].length + 1));
      const position = traceMapping.originalPositionFor(map, { line: line + 1, column });
      lookups.push([line, column, position.line === null ? null : position.line - 1, position.column]);
    }
    writeFileSync(join(dir, 'trace-mapping.json'), JSON.stringify(lookups));
  }
}

console.log(`Source map sizes for ${filename}, without \`sourcesContent\`:\n`);
console.log('| scenario | hires | segments | `mappings` | `rangeMappings` | JSON | gzip | brotli |');
console.log('| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |');
for (const row of rows) {
  console.log(
    `| ${row.scenario} | ${row.mode} | ${row.segments} | ${kib(row.mappings)} | ${kib(row.rangeMappings)} | ${
      kib(row.json)
    } | ${kib(row.gzip)} | ${kib(row.brotli)} |`,
  );
}
