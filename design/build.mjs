// Builds every platform's design tokens from design/tokens (W3C DTCG format)
// with Style Dictionary. `--check` builds into a temporary folder and fails
// when a committed output is stale.
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import StyleDictionary from "style-dictionary";
import { fileHeader, formattedVariables } from "style-dictionary/utils";

const designDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.dirname(designDir);
const tokens = (name) => path.join(designDir, "tokens", name);

export const outputs = {
  desktopCss: "apps/desktop/src/generated/design/tokens.css",
  desktopDarkCss: "apps/desktop/src/generated/design/tokens.dark.css",
  corePalette: "crates/app-rules/src/workspace/course_palette.rs",
  swiftLight: "bindings/apple-widgets/Sources/IsctWidgets/IsctTokens.swift",
  swiftDark: "bindings/apple-widgets/Sources/IsctWidgets/IsctTokensDark.swift",
  composeLight: "apps/android/app/src/main/java/app/isct/design/IsctTokens.kt",
  composeDark:
    "apps/android/app/src/main/java/app/isct/design/IsctTokensDark.kt",
  desktopThemes: "apps/desktop/src/generated/design/themes.css",
  desktopThemePreviews: "apps/desktop/src/generated/design/theme-previews.ts",
  desktopMotion: "apps/desktop/src/generated/design/motion.ts",
  swiftThemes: "apps/ios/IsctCompanion/Design/Generated/IsctThemes.swift",
  composeThemes: "apps/android/app/src/main/java/app/isct/design/IsctThemes.kt",
  androidColors: "apps/android/app/src/main/res/values/isct_tokens.xml",
};

const group =
  (...names) =>
  (token) =>
    names.includes(token.path[0]);
const not = (filter) => (token) => !filter(token);
// Page drag thresholds: only the phones drag pages.
const isGesture = (token) =>
  token.path[0] === "motion" && token.path[1] === "gesture";
const isTint = (token) =>
  token.path[0] === "course" && token.path[1] === "tint";
const isPalette = (token) =>
  token.path[0] === "course" && token.path[1] === "palette";
const isOnSolid = (token) =>
  token.path[0] === "course" && token.path[1] === "on-solid";

StyleDictionary.registerTransform({
  // CSS names stay the public variables shells and per-site CSS already use.
  name: "name/isct-css",
  type: "name",
  transform: ({ path: p }) =>
    p[0] === "color"
      ? p.slice(1).join("-")
      : p[0] === "shadow"
        ? "shadow"
        : p[0] === "font"
          ? ["font", ...p.slice(2)].join("-")
          : p.join("-"),
});
StyleDictionary.registerTransform({
  name: "value/percent",
  type: "value",
  filter: isTint,
  transform: (token) => `${Math.round(token.$value * 100)}%`,
});
StyleDictionary.registerTransform({
  name: "size/swift/px",
  type: "value",
  filter: (token) => token.$type === "dimension",
  transform: (token) => `CGFloat(${parseFloat(token.$value)})`,
});
StyleDictionary.registerTransform({
  // A TimeInterval for SwiftUI animations.
  name: "time/swift/seconds",
  type: "value",
  filter: (token) => token.$type === "duration",
  transform: (token) => `${parseFloat(token.$value) / 1000}`,
});
StyleDictionary.registerTransform({
  // Milliseconds, as Compose's tween() takes them.
  name: "time/compose/ms",
  type: "value",
  filter: (token) => token.$type === "duration",
  transform: (token) => `${parseFloat(token.$value)}`,
});
StyleDictionary.registerTransform({
  name: "size/compose/px",
  type: "value",
  filter: (token) => token.$type === "dimension",
  transform: (token) => `${parseFloat(token.$value)}.dp`,
});

const darkSelectors = [
  [':root[data-appearance="dark"]'],
  [
    "@media (prefers-color-scheme: dark)",
    ':root:not([data-appearance="light"])',
  ],
];
StyleDictionary.registerFormat({
  // The dark theme applies when chosen, or when the system is dark and the
  // user has not chosen light.
  name: "css/isct-dark",
  format: async ({ dictionary, file }) => {
    const header = await fileHeader({ file });
    const body = (depth) =>
      formattedVariables({ format: "css", dictionary, usesDtcg: true })
        .split("\n")
        .map((line) => "  ".repeat(depth - 1) + line)
        .join("\n");
    const blocks = darkSelectors.map((selectors) => {
      const depth = selectors.length;
      const open = selectors
        .map((selector, i) => `${"  ".repeat(i)}${selector} {`)
        .join("\n");
      const close = selectors
        .map((_, i) => `${"  ".repeat(depth - 1 - i)}}`)
        .join("\n");
      return `${open}\n${"  ".repeat(depth)}color-scheme: dark;\n${body(depth)}\n${close}`;
    });
    return `${header}${blocks.join("\n")}\n`;
  },
});
StyleDictionary.registerFormat({
  name: "rust/course-palette",
  format: ({ dictionary }) => {
    const colors = dictionary.allTokens
      .filter(isPalette)
      .sort((a, b) => Number(a.path[2]) - Number(b.path[2]))
      .map((token) => `"${token.$value}"`);
    return [
      "// Do not edit directly; generated by design/build.mjs from design/tokens/course.json.",
      `pub const COURSE_PALETTE: [&str; ${colors.length}] = [`,
      `    ${colors.join(", ")},`,
      "];",
      "",
    ].join("\n");
  },
});

const cssTransforms = [
  "attribute/cti",
  "name/isct-css",
  "value/percent",
  "color/css",
  "cubicBezier/css",
  "shadow/css/shorthand",
  "fontFamily/css",
];
const swiftTransforms = [
  "attribute/cti",
  "name/camel",
  "color/ColorSwiftUI",
  "size/swift/px",
  "time/swift/seconds",
];
const composeTransforms = [
  "attribute/cti",
  "name/camel",
  "color/composeColor",
  "size/compose/px",
  "time/compose/ms",
];
// Phones take fonts, type sizes, shadows and easing curves from the
// platform (system text styles, springs).
const mobileToken = (token) =>
  group("color", "radius", "space", "course", "hero", "motion", "map")(token) &&
  token.$type !== "cubicBezier";

// Background themes (tokens/theme.json) replace only the neutrals; the
// default, warm, is the base colour files. Every shell gets one table of
// themes by id with a light and a dark set.
const neutrals = [
  "bg",
  "surface",
  "surface-2",
  "surface-3",
  "line",
  "line-strong",
  "ink",
  "muted",
];
const camel = (name) => name.replace(/-(\w)/g, (_, c) => c.toUpperCase());
const generated = (source) =>
  `Do not edit directly; generated by design/build.mjs from ${source}.`;

async function readThemes() {
  const json = async (name) => JSON.parse(await readFile(tokens(name), "utf8"));
  const [light, dark, theme] = await Promise.all([
    json("color.light.json"),
    json("color.dark.json"),
    json("theme.json"),
  ]);
  const pick = (group) =>
    Object.fromEntries(neutrals.map((name) => [name, group[name].$value]));
  const themes = { warm: { light: pick(light.color), dark: pick(dark.color) } };
  for (const [id, value] of Object.entries(theme.theme)) {
    if (id.startsWith("$")) continue;
    themes[id] = { light: pick(value.light), dark: pick(value.dark) };
  }
  return themes;
}

function themesCss(themes) {
  const body = (set, indent) =>
    neutrals.map((name) => `${indent}--${name}: ${set[name]};`).join("\n");
  const blocks = [];
  for (const [id, { light, dark }] of Object.entries(themes)) {
    if (id === "warm") continue;
    const root = `:root[data-theme="${id}"]`;
    blocks.push(`${root} {\n${body(light, "  ")}\n}`);
    // Two attributes outrank tokens.dark.css's one, in either dark case.
    blocks.push(`${root}[data-appearance="dark"] {\n${body(dark, "  ")}\n}`);
    blocks.push(
      `@media (prefers-color-scheme: dark) {\n  ${root}:not([data-appearance="light"]) {\n${body(dark, "    ")}\n  }\n}`,
    );
  }
  return `/**\n * ${generated("design/tokens/theme.json")}\n */\n\n${blocks.join("\n")}\n`;
}

// The swatches draw each theme in the appearance on screen, so a dark
// window shows the dark sets rather than five near-white dots.
function themePreviews(themes) {
  const swatch = ({ bg, surface }) => ({ bg, surface });
  const previews = Object.fromEntries(
    Object.entries(themes).map(([id, { light, dark }]) => [
      id,
      { light: swatch(light), dark: swatch(dark) },
    ]),
  );
  return `// ${generated("design/tokens/color.light.json, color.dark.json and theme.json")}\n\nexport const themePreviews = ${JSON.stringify(previews, null, 2)} as const;\n`;
}

function androidColors(light) {
  return `<!-- ${generated("design/tokens/color.light.json")} -->\n<resources>\n    <color name="isct_bg">${light.bg}</color>\n</resources>\n`;
}

const rgb = (hex) =>
  [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);

function themesSwift(themes) {
  const color = (hex) => {
    const [r, g, b] = rgb(hex).map((v) => v.toFixed(3));
    return `Color(red: ${r}, green: ${g}, blue: ${b})`;
  };
  const set = (values) =>
    `IsctNeutrals(${neutrals.map((name) => `${camel(name)}: ${color(values[name])}`).join(", ")})`;
  const rows = Object.entries(themes).map(
    ([id, { light, dark }]) =>
      `        "${id}": (light: ${set(light)},\n                dark: ${set(dark)}),`,
  );
  return [
    `// ${generated("design/tokens/theme.json")}`,
    "",
    "import SwiftUI",
    "",
    "public struct IsctNeutrals {",
    `    public let ${neutrals.map(camel).join(", ")}: Color`,
    "}",
    "",
    "public enum IsctThemes {",
    "    /// Background themes by id; `warm` is the default.",
    "    public static let all: [String: (light: IsctNeutrals, dark: IsctNeutrals)] = [",
    ...rows,
    "    ]",
    "}",
    "",
  ].join("\n");
}

function themesCompose(themes) {
  const color = (hex) => `Color(0xff${hex.slice(1)})`;
  const set = (values) =>
    `IsctNeutrals(${neutrals.map((name) => `${camel(name)} = ${color(values[name])}`).join(", ")})`;
  const rows = Object.entries(themes).map(
    ([id, { light, dark }]) =>
      `    "${id}" to (${set(light)} to\n      ${set(dark)}),`,
  );
  return [
    `// ${generated("design/tokens/theme.json")}`,
    "",
    "package app.isct.design",
    "",
    "import androidx.compose.ui.graphics.Color",
    "",
    "data class IsctNeutrals(",
    ...neutrals.map((name) => `  val ${camel(name)}: Color,`),
    ")",
    "",
    "/** Background themes by id, light to dark; `warm` is the default. */",
    "val IsctThemes: Map<String, Pair<IsctNeutrals, IsctNeutrals>> = mapOf(",
    ...rows,
    ")",
    "",
  ].join("\n");
}

// The desktop code that takes numbers: its springs (spring-scroll.ts) read the
// settle, a Mantine transition its duration.
async function desktopMotion() {
  const { motion } = JSON.parse(await readFile(tokens("motion.json"), "utf8"));
  const seconds = (token) => parseFloat(token.$value) / 1000;
  return `// ${generated("design/tokens/motion.json")}\n\n/** \`--motion-duration-base\` in milliseconds. */\nexport const baseDuration = ${seconds(motion.duration.base) * 1000};\nexport const settle = ${JSON.stringify(
    {
      duration: seconds(motion.duration.slow),
      bounce: motion.gesture["settle-bounce"].$value,
    },
    null,
    2,
  )} as const;\n`;
}

async function buildThemes(out) {
  const themes = await readThemes();
  for (const [file, text] of [
    [outputs.desktopThemes, themesCss(themes)],
    [outputs.desktopThemePreviews, themePreviews(themes)],
    [outputs.swiftThemes, themesSwift(themes)],
    [outputs.composeThemes, themesCompose(themes)],
    [outputs.androidColors, androidColors(themes.warm.light)],
    [outputs.desktopMotion, await desktopMotion()],
  ]) {
    const target = path.join(out, file);
    await mkdir(path.dirname(target), { recursive: true });
    await writeFile(target, text);
  }
}

async function build(out) {
  const at = (file) => path.join(out, path.dirname(file)) + path.sep;
  const name = (file) => path.basename(file);
  const options = { usesDtcg: true, log: { verbosity: "silent" } };
  const light = [
    tokens("color.light.json"),
    tokens("course.json"),
    tokens("shape.json"),
    tokens("motion.json"),
  ];
  const runs = [
    new StyleDictionary({
      ...options,
      source: light,
      platforms: {
        desktop: {
          transforms: cssTransforms,
          buildPath: at(outputs.desktopCss),
          files: [
            {
              destination: name(outputs.desktopCss),
              format: "css/variables",
              filter: (token) =>
                (group(
                  "color",
                  "shadow",
                  "radius",
                  "space",
                  "type",
                  "font",
                  "workspace",
                  "hero",
                  "motion",
                )(token) &&
                  !isGesture(token)) ||
                isTint(token) ||
                isOnSolid(token),
            },
          ],
        },
        core: {
          transforms: ["attribute/cti", "name/camel"],
          buildPath: at(outputs.corePalette),
          files: [
            {
              destination: name(outputs.corePalette),
              format: "rust/course-palette",
              filter: isPalette,
            },
          ],
        },
      },
    }),
    new StyleDictionary({
      ...options,
      source: [tokens("color.dark.json")],
      platforms: {
        desktop: {
          transforms: cssTransforms,
          buildPath: at(outputs.desktopDarkCss),
          files: [
            {
              destination: name(outputs.desktopDarkCss),
              format: "css/isct-dark",
            },
          ],
        },
        ios: {
          transforms: swiftTransforms,
          buildPath: at(outputs.swiftDark),
          files: [
            {
              destination: name(outputs.swiftDark),
              format: "ios-swift/class.swift",
              filter: group("color", "hero"),
              options: { className: "IsctTokensDark", import: ["SwiftUI"] },
            },
          ],
        },
        android: {
          transforms: composeTransforms,
          buildPath: at(outputs.composeDark),
          files: [
            {
              destination: name(outputs.composeDark),
              format: "compose/object",
              filter: group("color", "hero"),
              options: {
                className: "IsctTokensDark",
                packageName: "app.isct.design",
              },
            },
          ],
        },
      },
    }),
    new StyleDictionary({
      ...options,
      source: [
        ...light,
        tokens("map.json"),
        path.join(designDir, "platforms", "mobile.json"),
      ],
      platforms: {
        ios: {
          transforms: swiftTransforms,
          buildPath: at(outputs.swiftLight),
          files: [
            {
              destination: name(outputs.swiftLight),
              format: "ios-swift/class.swift",
              filter: mobileToken,
              options: { className: "IsctTokens", import: ["SwiftUI"] },
            },
          ],
        },
        android: {
          transforms: composeTransforms,
          buildPath: at(outputs.composeLight),
          files: [
            {
              destination: name(outputs.composeLight),
              format: "compose/object",
              filter: mobileToken,
              options: {
                className: "IsctTokens",
                packageName: "app.isct.design",
              },
            },
          ],
        },
      },
    }),
  ];
  for (const run of runs) await run.buildAllPlatforms();
  await buildThemes(out);
}

export async function staleOutputs() {
  const out = await mkdtemp(path.join(tmpdir(), "isct-design-"));
  try {
    await build(out);
    const stale = [];
    for (const file of Object.values(outputs)) {
      const fresh = await readFile(path.join(out, file), "utf8");
      const committed = await readFile(path.join(repoRoot, file), "utf8").catch(
        () => null,
      );
      // Git may check out CRLF on Windows; line endings do not change tokens.
      if (
        fresh.replaceAll("\r\n", "\n") !== committed?.replaceAll("\r\n", "\n")
      )
        stale.push(file);
    }
    return stale;
  } finally {
    await rm(out, { recursive: true, force: true });
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  if (process.argv.includes("--check")) {
    const stale = await staleOutputs();
    if (stale.length) {
      console.error(
        `Stale design tokens; run yarn design:tokens:\n${stale.join("\n")}`,
      );
      process.exit(1);
    }
  } else {
    await build(repoRoot);
  }
}
