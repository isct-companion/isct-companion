// What a colour, a radius or a gap may be is the design tokens' to say
// (docs/code-quality.md §1); layout is Prettier's. Stylelint checks that the
// style files keep to the tokens and that a module styles its own elements.

/** A length on or between the steps of the spacing scale (2px to 32px). */
const scaleStep = /(?<![\w.-])-?(?:[2-9]|[12]\d|3[0-2])(?:\.\d+)?px/;
const anyPx = /\d*\.?\d+(?:px|r?em)/;

/** @type {import("stylelint").Config} */
export default {
  extends: ["stylelint-config-recommended-scss"],
  ignoreFiles: ["dist/**", "src/generated/**"],
  reportNeedlessDisables: true,
  reportDescriptionlessDisables: true,
  rules: {
    // Order carries meaning here: a rule sits with the part it describes.
    "no-descending-specificity": null,
    "selector-pseudo-class-no-unknown": [
      true,
      { ignorePseudoClasses: ["global"] },
    ],
    "color-no-hex": true,
    "color-named": "never",
    "function-disallowed-list": [
      ["rgb", "rgba", "hsl", "hsla"],
      { message: "Use a colour role from design/tokens." },
    ],
    "declaration-property-value-disallowed-list": [
      {
        "/^border(-[a-z]+)*-radius$/": [/(?<![\w.-])(?!999px)\d*\.?\d+px/],
        "font-size": [anyPx],
        "/^(padding|margin)/": [scaleStep],
        "/^((row|column)-)?gap$/": [scaleStep],
        // How long the interface takes to answer. Seconds are a loop or a
        // demonstration, and a delay staggers a list: neither has a role.
        "/^(transition|animation)(-duration)?$/": [/(?<![\w.-])\d+ms\b/],
      },
      { message: "Use a role token from design/tokens (var(--…))." },
    ],
    // A control's look comes from the theme or a class on it. A rule that
    // finds it by tag reaches into Mantine's own elements.
    "selector-disallowed-list": [
      [/(^|[\s>+~(,])(button|input|select|textarea)(?![\w-])/],
      { message: "Give the control a class, or set it in the theme." },
    ],
  },
  overrides: [
    {
      // The global sheet is where the native elements get their base.
      files: ["src/styles.scss", "src/components/ui/**/*.scss"],
      rules: { "selector-disallowed-list": null },
    },
    {
      // Styles HTML that a document brings along: elements without classes,
      // sized by the document's own text.
      files: ["src/features/markdown-viewer/viewer.css"],
      rules: {
        "selector-disallowed-list": null,
        "declaration-property-value-disallowed-list": null,
      },
    },
  ],
};
