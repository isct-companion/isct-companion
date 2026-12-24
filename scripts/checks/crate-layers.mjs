// Checks the layering of Core's crates (slotledger `9ghrzq`, `ygjage`, `p8pkm3`):
// which of our crates each may depend on, which outside crates a layer must
// not carry, which modules a crate's files may name, that SQL stays in
// app-local, and that the school's addresses stay in one file.
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "../..");

const ordered = ["app-rules", "app-infra", "app-local", "app-school", "app-jobs", "app-core"];
const genericModuleNames = new Set(["utils", "helpers", "common"]);

// Our crates each layer may name. A crate missing here is not layered yet.
const allowed = {
  "app-rules": [],
  "app-infra": ["app-rules"],
  "app-local": ["app-rules", "app-infra"],
  "app-school": ["app-rules", "app-infra", "tool-printer", "tool-vpn"],
  "app-jobs": ["app-rules", "app-infra", "app-local", "app-school"],
  "app-core": ["app-rules", "app-infra", "app-local", "app-school", "app-jobs", "tool-matrix"],
  // The entry points: Core through app-core alone, and the tools they carry.
  "app-ffi": ["app-core", "tool-matrix"],
  "isct-companion": ["app-core", "tool-matrix", "tool-vpn"],
  // The tools stand apart from Core's layers.
  "tool-matrix": [],
  "tool-vpn": [],
  "tool-vpn-helper": ["tool-vpn"],
  "tool-printer": [],
};

// Outside crates a layer must not carry: they are how it would do the IO
// that belongs to another layer.
const refused = {
  "app-rules": ["tokio", "tokio-util", "rusqlite", "reqwest", "rustls", "keyring"],
  "app-infra": ["rusqlite"],
  "app-local": ["reqwest", "rustls"],
  "app-school": ["rusqlite"],
};
// The same, except that tests may look into a file the store keeps.
const refusedOutsideTests = {
  "app-jobs": ["rusqlite"],
  "app-core": ["rusqlite"],
  "app-ffi": ["rusqlite"],
  "isct-companion": ["rusqlite"],
};

// A crate above the store names its `Transaction` and `Connection` only to
// hand them back, and the compiler cannot keep it from running a statement on
// one, so this does. `prepare`, `execute` and `query` are other things'
// methods too: they count on a connection by its usual names, and elsewhere
// the statement they are given counts.
const sqlCalls =
  /\.\s*(?:query_(?:row|map|one|and_then|row_and_then)|prepare_(?:cached|with_flags)|execute_batch|pragma_(?:update|query)\w*|transaction_with_behavior|unchecked_transaction)\s*(?=\()|\b(?:connection|conn|transaction|tx)\s*\.\s*(?:prepare|execute|query)\s*(?=\()/g;
const sqlStatement =
  /^[\s\\]*(?:(?:SELECT|PRAGMA|VACUUM|SAVEPOINT|ATTACH|DETACH)\b|WITH\s[^"]*?\bAS\s*\(|(?:BEGIN|COMMIT|ROLLBACK)\s*(?:;|$|(?:IMMEDIATE|EXCLUSIVE|DEFERRED|TRANSACTION|TO)\b)|(?:INSERT|REPLACE)\s[^"]*?\bINTO\b|UPDATE\s+\S[^"]*?\bSET\b|DELETE\s+FROM\b|(?:CREATE|DROP|ALTER)\s+(?:\w+\s+)*(?:TABLE|INDEX|TRIGGER|VIEW)\b)/;

// The one file that spells the school's hosts and addresses, and what such a
// literal looks like anywhere else.
const schoolAddresses = "crates/app-rules/src/school/addresses.rs";
// Prose names a host between spaces; an address in code starts the literal or
// follows a slash or a quote.
const schoolAddress = /(?:^|[\/'"`])\.?(?:[\w-]+\.)*(?:isct\.ac\.jp|titech\.ac\.jp|ex-tic\.com)(?=[\/?:'"`$]|$)/;

// `app-infra` holds HTTP beside the clock and durable files the store needs.
// The compiler cannot keep the store off its HTTP client, so this does.
const storeMayNotName = /\bapp_infra::http\b/;

// What the pure rules may not call. Types such as `Instant` may pass through
// as arguments; only reading the world is refused.
const impure = [
  /\bInstant::now\b/,
  /\bSystemTime::now\b/,
  /\b(?:Utc|Local)::now\b/,
  /\bstd::(?:fs|thread|net|process|env)\b/,
];

const metadata = JSON.parse(
  execFileSync("cargo", ["metadata", "--format-version", "1", "--no-deps", "--locked"], {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  }),
);
const ours = new Set(metadata.packages.map((p) => p.name));
const problems = [];

for (const pkg of metadata.packages) {
  const layer = allowed[pkg.name];
  if (!layer) continue;
  for (const dep of pkg.dependencies) {
    // A build script runs on the host and is not part of the layer.
    if (dep.kind === "build") continue;
    if (ours.has(dep.name) && !layer.includes(dep.name)) {
      problems.push(`${pkg.name} depends on ${dep.name}; it may name only: ${layer.join(", ") || "none of ours"}`);
    }
    const outsideTests = dep.kind === "dev" ? undefined : refusedOutsideTests[pkg.name];
    if (refused[pkg.name]?.includes(dep.name) || outsideTests?.includes(dep.name)) {
      problems.push(`${pkg.name} carries ${dep.name}, which belongs to another layer`);
    }
  }
}

function sources(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    // Tests may read fixtures and the clock.
    if (entry.isDirectory()) return entry.name === "tests" ? [] : sources(path);
    return entry.name.endsWith(".rs") ? [path] : [];
  });
}

// Where each comment and literal of a source is. Rust block comments nest, so
// once inside one, only its opening and closing tokens count.
function* ignoredSpans(source) {
  const ignored = /\/\/[^\n]*|\/\*|\b[bc]?r(#*)"(.*?)"\1|"((?:\\.|[^"\\])*)"|'(?:\\(?:u\{[\da-fA-F_]+\}|x[\da-fA-F]{2}|.)|[^'\\\n])'/gs;
  const block = /\/\*|\*\//g;
  for (let match; (match = ignored.exec(source)); ) {
    if (match[0] === "/*") {
      block.lastIndex = ignored.lastIndex;
      let depth = 1;
      for (let token; depth > 0 && (token = block.exec(source)); ) {
        depth += token[0] === "/*" ? 1 : -1;
      }
      ignored.lastIndex = block.lastIndex || source.length;
    }
    yield { start: match.index, end: ignored.lastIndex, text: match[2] ?? match[3] };
  }
}

// Blank comments and literals without moving source locations.
function rustCode(source) {
  let code = "";
  let end = 0;
  for (const span of ignoredSpans(source)) {
    code += source.slice(end, span.start) + source.slice(span.start, span.end).replace(/[^\n]/g, " ");
    end = span.end;
  }
  return code + source.slice(end);
}

// Find the first path segment of each branch in a use group. The caller
// examines just the group it needs, leaving nested paths to their own module.
function* useGroupMembers(code, start) {
  const tokens = /[\w]+|[{},]/g;
  tokens.lastIndex = start;
  let depth = 1;
  let first = true;
  for (let token; (token = tokens.exec(code)); ) {
    if (token[0] === "}") {
      if (--depth === 0) return;
    } else if (token[0] === "{") {
      depth++;
    } else if (depth === 1 && token[0] === ",") {
      first = true;
    } else if (depth === 1 && first) {
      first = false;
      yield { name: token[0], index: token.index };
    }
  }
}

function* crateMembers(code, depth) {
  for (const path of code.matchAll(/\b(crate|super(?:\s*::\s*super)*)\s*::\s*(\w+|\{)/g)) {
    const [, prefix, member] = path;
    // A super path only names a top-level module when it reaches the root.
    if (prefix !== "crate" && prefix.split("::").length !== depth) continue;
    if (member === "{") {
      yield* useGroupMembers(code, path.index + path[0].length);
    } else {
      yield { name: member, index: path.index };
    }
  }
}

for (const name of ordered) {
  if (!ours.has(name)) continue;
  const dir = join(root, "crates", name, "src");
  const lib = join(dir, "lib.rs");
  const libCode = rustCode(readFileSync(lib, "utf8"));
  const declarations = [...libCode.matchAll(
    /^[ \t]*(?:pub(?:\([^\n]*?\))?\s+)?mod\s+(\w+)\s*;/gm,
  )];
  const rank = new Map(declarations.map((declaration, index) => [declaration[1], index]));
  for (const declaration of declarations) {
    if (genericModuleNames.has(declaration[1])) {
      const line = libCode.slice(0, declaration.index).split("\n").length;
      problems.push(`${relative(root, lib)}:${line} names top-level module ${declaration[1]}; name its subject or state`);
    }
  }
  for (const file of sources(dir)) {
    if (file === lib) continue;
    const parts = relative(dir, file).split(sep);
    const [entry, child] = parts;
    const owner = entry.replace(/\.rs$/, "");
    if (!rank.has(owner)) continue;
    const source = readFileSync(file, "utf8");
    const location = (index) => `${relative(root, file)}:${source.slice(0, index).split("\n").length}`;
    if ((!child || relative(dir, file) === join(owner, "mod.rs")) && !source.startsWith("//!")) {
      problems.push(`${location(0)} must open with a //! sentence for module ${owner}`);
    }
    const code = rustCode(source);
    const depth = parts.at(-1) === "mod.rs" ? parts.length - 1 : parts.length;
    for (const { name: module, index } of crateMembers(code, depth)) {
      if (rank.get(module) > rank.get(owner)) {
        problems.push(`${location(index)} ${owner} -> ${module}; ${module} is declared later in lib.rs`);
      }
    }
  }
}

for (const file of sources(join(root, "crates/app-rules/src"))) {
  readFileSync(file, "utf8")
    .split("\n")
    .forEach((line, index) => {
      if (line.trimStart().startsWith("//")) return;
      const hit = impure.find((pattern) => pattern.test(line));
      if (hit) problems.push(`${relative(root, file)}:${index + 1} reads the world (${hit.source}); pass the value in`);
    });
}

if (ours.has("app-local")) {
  for (const file of sources(join(root, "crates/app-local/src"))) {
    readFileSync(file, "utf8")
      .split("\n")
      .forEach((line, index) => {
        if (line.trimStart().startsWith("//")) return;
        if (storeMayNotName.test(line)) problems.push(`${relative(root, file)}:${index + 1} reaches the network from the store`);
      });
  }
}

for (const pkg of metadata.packages) {
  if (!allowed[pkg.name] || pkg.name === "app-local") continue;
  for (const file of sources(join(dirname(pkg.manifest_path), "src"))) {
    const source = readFileSync(file, "utf8");
    const report = (index, what) =>
      problems.push(`${relative(root, file)}:${source.slice(0, index).split("\n").length} ${what}; only app-local runs SQL`);
    for (const { 0: call, index } of rustCode(source).matchAll(sqlCalls)) {
      report(index, `calls ${call.replace(/\s+/g, "")}()`);
    }
    for (const { start, text } of ignoredSpans(source)) {
      if (text !== undefined && sqlStatement.test(text)) report(start, "holds a SQL statement");
    }
  }
}

// A literal that is one of the school's hosts or addresses belongs to
// `schoolAddresses` (slotledger `approach/school-provider-boundary`). Prose
// that mentions one, and the VPN helper, which carries no app crate, are
// left alone. The scripts Core runs in a page take theirs from Core.
const pageScripts = join(root, "crates/app-school/assets");
for (const name of readdirSync(pageScripts).filter((name) => name.endsWith(".js"))) {
  readFileSync(join(pageScripts, name), "utf8")
    .split("\n")
    .forEach((line, index) => {
      if (schoolAddress.test(line)) problems.push(`crates/app-school/assets/${name}:${index + 1} spells a school address`);
    });
}
for (const pkg of metadata.packages) {
  if (!allowed[pkg.name] || pkg.name === "tool-vpn-helper") continue;
  for (const file of sources(join(dirname(pkg.manifest_path), "src"))) {
    if (relative(root, file).split(sep).join("/") === schoolAddresses) continue;
    const source = readFileSync(file, "utf8");
    for (const { start, text } of ignoredSpans(source)) {
      if (text !== undefined && schoolAddress.test(text)) {
        const line = source.slice(0, start).split("\n").length;
        problems.push(`${relative(root, file)}:${line} spells a school address; name it in ${schoolAddresses}`);
      }
    }
  }
}

if (problems.length) {
  console.error(problems.join("\n"));
  process.exit(1);
}
console.log(`Crate layers hold (${Object.keys(allowed).filter((name) => ours.has(name)).join(", ")}).`);
