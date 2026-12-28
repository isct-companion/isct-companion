import babelParser from "@babel/eslint-parser";
import { defineConfig, globalIgnores } from "eslint/config";
import reactHooks from "eslint-plugin-react-hooks";

// Types are `tsc`'s to check and layout is Prettier's. ESLint checks what
// neither sees: how React's hooks are used.
//
// Babel parses the TypeScript because typescript-eslint does not: it calls
// the compiler's JavaScript API, which TypeScript 7 no longer has.
const parsedAs = (...plugins) => ({
  parser: babelParser,
  parserOptions: {
    requireConfigFile: false,
    babelOptions: {
      babelrc: false,
      configFile: false,
      parserOpts: { plugins },
    },
  },
});

export default defineConfig(
  globalIgnores(["dist", "src/generated"]),
  { files: ["**/*.ts"], languageOptions: parsedAs("typescript") },
  { files: ["**/*.tsx"], languageOptions: parsedAs("typescript", "jsx") },
  {
    files: ["src/**/*.{ts,tsx}", "tests/**/*.{ts,tsx}"],
    linterOptions: { reportUnusedDisableDirectives: "error" },
    plugins: { "react-hooks": reactHooks },
    rules: {
      "react-hooks/rules-of-hooks": "error",
      "react-hooks/exhaustive-deps": "error",
    },
  },
  {
    // Controls come from Mantine itself, in the theme's look. These three
    // have a version of ours that does more, so the plain one is a mistake.
    files: ["src/**/*.{ts,tsx}"],
    ignores: ["src/components/ui/**"],
    rules: {
      "no-restricted-imports": [
        "error",
        {
          paths: [
            {
              name: "@mantine/core",
              importNames: ["Modal", "Drawer", "Skeleton"],
              message: "Import it from components/ui.",
            },
          ],
        },
      ],
    },
  },
);
