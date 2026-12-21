#!/usr/bin/env node
// Writes the glyphs Android's campus map draws its labels with while it has
// no network (`resources/map-glyphs`). MapLibre draws CJK text with the
// system font itself and asks the glyph server for everything else; a range
// it cannot read keeps every label of that tile waiting, so each range a
// label reaches ships, holding only the characters used: printable ASCII and
// the other characters the published campus map's names and labels contain.
// Rerun when the map's labels gain a character outside those.
//
//   node scripts/android/map-glyphs.mjs

import { mkdirSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { gunzipSync } from "node:zlib";

// SceneStyle.kt's FONT_REGULAR and FONT_BOLD.
const FONTSTACKS = ["Noto Sans Regular", "Noto Sans Bold"];
const GLYPHS = "https://api.isctcomp.app/basemap/fonts";
const MAP = "https://data.isctcomp.app/campus-map/v3/campus-map.json.gz";
const OUT = join(
  dirname(fileURLToPath(import.meta.url)),
  "../../resources/map-glyphs/glyphs",
);

// MapLibre's own rule for the characters it draws with the system font
// (`util::i18n::allowsFixedWidthGlyphGeneration`, BMP only).
const LOCAL = [
  [0x02ea, 0x02eb], [0x1100, 0x11ff], [0x2e80, 0x2fdf], [0x3000, 0x30ff],
  [0x3105, 0x312f], [0x3131, 0x318e], [0x31a0, 0x4dbf], [0x4e00, 0xa48c],
  [0xa490, 0xa4c6], [0xa960, 0xa97c], [0xac00, 0xd7af], [0xd7b0, 0xd7c6],
  [0xd7cb, 0xd7fb], [0xf900, 0xfa6d], [0xfa70, 0xfad9], [0xfe10, 0xfe1f],
  [0xfe30, 0xfe4f], [0xff00, 0xffef],
];
const local = (code) => LOCAL.some(([from, to]) => code >= from && code <= to);

/** The text a map label can show: building names and unit labels. */
function labelCharacters(map) {
  const codes = new Set();
  const add = (text) => {
    for (const char of text ?? "") codes.add(char.codePointAt(0));
  };
  for (const building of map.buildings ?? []) {
    for (const name of Object.values(building.name ?? {})) add(name);
  }
  for (const unit of map.units ?? []) add(unit.label);
  return codes;
}

function varint(bytes, at) {
  let value = 0;
  let shift = 0;
  for (;;) {
    const byte = bytes[at++];
    value += (byte & 0x7f) * 2 ** shift;
    if (byte < 0x80) return [value, at];
    shift += 7;
  }
}

/** The protobuf fields of one message, each with its bytes from `start`
 * to `end` and, for a varint, its `value`; length-delimited ones also give
 * their content's start (`body`). */
function fields(bytes) {
  const out = [];
  for (let at = 0; at < bytes.length; ) {
    const start = at;
    let key;
    let value;
    [key, at] = varint(bytes, at);
    const type = key & 7;
    if (type === 0) {
      [value, at] = varint(bytes, at);
      out.push({ field: key >> 3, start, end: at, value });
    } else if (type === 2) {
      let length;
      [length, at] = varint(bytes, at);
      out.push({ field: key >> 3, start, end: at + length, body: at });
      at += length;
    } else throw new Error(`unexpected wire type ${type}`);
  }
  return out;
}

function encodeVarint(value) {
  const bytes = [];
  for (; value >= 128; value = Math.floor(value / 128)) bytes.push((value % 128) | 0x80);
  bytes.push(value);
  return bytes;
}

function lengthPrefixed(field, parts) {
  const length = parts.reduce((sum, part) => sum + part.length, 0);
  return [Uint8Array.from([(field << 3) | 2, ...encodeVarint(length)]), ...parts];
}

/** The range file with only the glyphs whose id is in `keep`
 * (glyphs.proto: glyphs.stacks = 1; fontstack.glyphs = 3; glyph.id = 1). */
function subset(bytes, keep) {
  const parts = [];
  for (const stack of fields(bytes).filter(({ field }) => field === 1)) {
    const content = bytes.subarray(stack.body, stack.end);
    const kept = fields(content)
      .filter(({ field, body, end }) => {
        if (field !== 3) return true;
        const id = fields(content.subarray(body, end)).find((inner) => inner.field === 1);
        return keep.has(id.value);
      })
      .map(({ start, end }) => content.subarray(start, end));
    parts.push(...lengthPrefixed(1, kept));
  }
  return Buffer.concat(parts);
}

const map = JSON.parse(gunzipSync(Buffer.from(await (await fetch(MAP)).arrayBuffer())));
const keep = new Set();
for (let code = 0x20; code <= 0x7e; code++) keep.add(code);
for (const code of labelCharacters(map)) if (code > 0x7e && !local(code)) keep.add(code);
const ranges = [...new Set([...keep].map((code) => code - (code % 256)))].sort((a, b) => a - b);

rmSync(OUT, { recursive: true, force: true });
for (const stack of FONTSTACKS) {
  mkdirSync(join(OUT, stack), { recursive: true });
  for (const from of ranges) {
    const range = `${from}-${from + 255}`;
    const response = await fetch(`${GLYPHS}/${encodeURIComponent(stack)}/${range}.pbf`);
    if (!response.ok) throw new Error(`${stack} ${range}: HTTP ${response.status}`);
    const bytes = new Uint8Array(await response.arrayBuffer());
    writeFileSync(join(OUT, stack, `${range}.pbf`), subset(bytes, keep));
  }
  console.log(stack, readdirSync(join(OUT, stack)).join(" "));
}
console.log(
  "characters:",
  [...keep].filter((code) => code > 0x7e).map((code) => String.fromCodePoint(code)).join(""),
);
