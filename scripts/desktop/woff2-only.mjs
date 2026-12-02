// Every WebView the frontend runs in (WKWebView and WebView2 on desktop, the
// Android and iOS WebViews behind the Markdown viewer) loads WOFF2, so an
// @font-face keeps only its WOFF2 sources and the WOFF/TTF copies are never
// emitted. KaTeX is the only stylesheet that declares fonts today.
//
// A PostCSS plugin, not a Vite transform: Vite inlines a CSS @import (Milkdown's
// latex.css pulls in KaTeX's stylesheet that way) by reading the file itself,
// without running plugin transforms on it, and it resolves url()s only after
// every PostCSS plugin has run (OnceExit), so dropped sources are never bundled.

/** @type {import("postcss").Plugin} */
export const woff2Only = {
  postcssPlugin: "woff2-only",
  Once(root, { list }) {
    root.walkAtRules("font-face", (rule) => {
      rule.walkDecls("src", (decl) => {
        const woff2 = list
          .comma(decl.value)
          .filter((source) => /format\(\s*["']?woff2["']?\s*\)/.test(source));
        if (!woff2.length)
          throw decl.error("@font-face offers no WOFF2 source to keep");
        decl.value = woff2.join(", ");
      });
    });
  },
};
