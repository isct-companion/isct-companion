import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname } from "node:path";
import { defineConfig, loadEnv, normalizePath } from "vite";
import react from "@vitejs/plugin-react";
import { viteStaticCopy } from "vite-plugin-static-copy";
import { googleDriveClientId } from "../../scripts/lib/oauth-config.mjs";
import { thirdPartyNotices } from "../../scripts/desktop/third-party-notices.mjs";
import { interactionTrace } from "../../scripts/desktop/interaction-trace.mjs";
import { developmentVersion } from "../../scripts/lib/build-version.mjs";
import { targetOs } from "../../scripts/desktop/desktop-target.mjs";
import { woff2Only } from "../../scripts/desktop/woff2-only.mjs";

const { version } = JSON.parse(
  readFileSync(new URL("./package.json", import.meta.url), "utf8"),
) as { version: string };

// The frontend is compiled for one desktop target, like the Rust side. The
// Tauri CLI names it when it runs beforeDevCommand / beforeBuildCommand
// (`yarn desktop:dev`, `yarn desktop:build --target …`); a frontend built on
// its own must name it the same way.
const target = process.env.TAURI_ENV_TARGET_TRIPLE;
if (!target)
  throw new Error(
    "TAURI_ENV_TARGET_TRIPLE is not set. Build through `yarn desktop:dev` or `yarn desktop:build`, or set it to the desktop target (for example aarch64-apple-darwin or x86_64-pc-windows-msvc).",
  );

// PDF.js fetches these at runtime: CMaps for non-embedded CJK fonts, the
// standard 14 fonts, and the JBIG2/JPEG 2000/ICC decoders. PdfDocument.tsx
// points getDocument() at the copies under pdfjs/.
const pdfjsRoot = normalizePath(
  dirname(createRequire(import.meta.url).resolve("pdfjs-dist/package.json")),
);
const pdfjsData = [
  ...["cmaps", "standard_fonts", "iccs"].map((folder) => ({
    src: `${pdfjsRoot}/${folder}/*`,
    dest: `pdfjs/${folder}`,
  })),
  {
    // Only the three decoders and their notices. quickjs-eval.* serves PDF
    // scripts (pdf.sandbox), which the reader never loads, and the worker
    // imports *_nowasm_fallback.js only when WebAssembly fails, which it
    // does not in WKWebView or WebView2 (the app sets no CSP).
    src: `${pdfjsRoot}/wasm/{jbig2.wasm,openjpeg.wasm,qcms_bg.wasm,LICENSE*JBIG2,LICENSE*OPENJPEG,LICENSE*QCMS}`,
    dest: "pdfjs/wasm",
  },
].map((copy) => ({ ...copy, rename: { stripBase: true as const } }));

export default defineConfig(({ command, mode }) => {
  const trace =
    command === "serve" &&
    loadEnv(mode, process.cwd(), "VITE_").VITE_INTERACTION_TRACE === "1";
  return {
    plugins: [
      react(),
      viteStaticCopy({ targets: pdfjsData }),
      thirdPartyNotices(),
      trace && interactionTrace(),
    ],
    // `@app` and `@repo`, as tsconfig.app.json names them.
    resolve: { tsconfigPaths: true },
    css: { postcss: { plugins: [woff2Only] } },
    base: "./",
    build: {
      outDir: "dist",
    },
    server: {
      port: 4173,
      watch: {
        ignored: ["**/target/**"],
      },
    },
    define: {
      "import.meta.env.ISCT_DEV_BUILD": JSON.stringify(
        command === "serve" || process.env.TAURI_ENV_DEBUG === "true",
      ),
      "import.meta.env.ISCT_INTERACTION_TRACE": JSON.stringify(trace),
      "import.meta.env.ISCT_TARGET_OS": JSON.stringify(targetOs(target)),
      __APP_VERSION__: JSON.stringify(
        process.env.ISCT_APP_VERSION ??
          (command === "serve" ? developmentVersion(version) : version),
      ),
      __GOOGLE_DRIVE_CLIENT_ID__: JSON.stringify(
        googleDriveClientId("desktop"),
      ),
    },
  };
});
