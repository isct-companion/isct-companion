import babelParser from '@babel/eslint-parser'
import { defineConfig, globalIgnores } from 'eslint/config'
import reactHooks from 'eslint-plugin-react-hooks'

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
})

// The folders of src, lowest first: a file imports from its own layer and the
// ones before it, never from a later one (docs/development.md).
const layers = [
  'lib',
  'api',
  'platform',
  'stores',
  'hooks',
  'components',
  'features',
  'pages',
  'app',
]

// Controls come from Mantine itself, in the theme's look. These three have a
// version of ours that does more, so the plain one is a mistake.
const ownVersions = {
  name: '@mantine/core',
  importNames: ['Modal', 'Drawer', 'Skeleton'],
  message: 'Import it from components/ui.',
}

// Another folder is named from the root of src, so an import reads the same
// wherever its file sits; `./` stays for a file's own folder.
const parentFolders = {
  regex: '^\\.\\./',
  message: 'Import it through @app (src) or @repo (the repository).',
}

const importRule = (depth, paths) => [
  'error',
  {
    paths,
    patterns: [
      parentFolders,
      ...layers.slice(depth + 1).map((above) => ({
        group: [`@app/${above}/**`],
        message: `src/${layers[depth]} sits under src/${above} and does not import from it.`,
      })),
    ],
  },
]

export default defineConfig(
  globalIgnores(['dist', 'src/generated']),
  { files: ['**/*.ts'], languageOptions: parsedAs('typescript') },
  { files: ['**/*.tsx'], languageOptions: parsedAs('typescript', 'jsx') },
  {
    files: ['src/**/*.{ts,tsx}', 'tests/**/*.{ts,tsx}'],
    linterOptions: { reportUnusedDisableDirectives: 'error' },
    plugins: { 'react-hooks': reactHooks },
    rules: {
      'react-hooks/rules-of-hooks': 'error',
      'react-hooks/exhaustive-deps': 'error',
      'no-nested-ternary': 'error',
      'no-restricted-imports': ['error', { patterns: [parentFolders] }],
    },
  },
  ...layers.map((layer, depth) => ({
    files: [`src/${layer}/**/*.{ts,tsx}`],
    rules: { 'no-restricted-imports': importRule(depth, [ownVersions]) },
  })),
  {
    files: ['src/components/ui/**/*.{ts,tsx}'],
    rules: {
      'no-restricted-imports': importRule(layers.indexOf('components'), []),
    },
  }
)
