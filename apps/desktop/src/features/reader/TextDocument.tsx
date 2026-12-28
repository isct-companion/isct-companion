import { Search } from "lucide-react";
import { Group, Text } from "@mantine/core";
import { createPortal } from "react-dom";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { EditorState } from "@codemirror/state";
import {
  EditorView,
  lineNumbers,
  highlightActiveLineGutter,
  keymap,
} from "@codemirror/view";
import {
  closeSearchPanel,
  findNext,
  findPrevious,
  getSearchQuery,
  openSearchPanel,
  search,
  searchKeymap,
  SearchQuery,
  setSearchQuery,
} from "@codemirror/search";
import {
  defaultHighlightStyle,
  HighlightStyle,
  syntaxHighlighting,
  StreamLanguage,
} from "@codemirror/language";
import { cpp } from "@codemirror/lang-cpp";
import { java } from "@codemirror/lang-java";
import { python } from "@codemirror/lang-python";
import { r } from "@codemirror/legacy-modes/mode/r";
import { t } from "../../i18n";
import { IconButton } from "../../components/ui";
import { FindBar } from "./FindBar";
import { ReaderTools } from "./ReaderPane";
import styles from "./reader.module.scss";

/** CodeMirror's default tag groups, coloured with the role tokens instead of
 * its fixed light-theme hexes, so code follows light and dark mode the way
 * the rest of the app does. Keyed by the default style's own colours. */
const TOKEN_COLOURS: Record<string, string> = {
  "#404740": "var(--muted)", // meta
  "#708": "var(--accent)", // keywords
  "#219": "var(--accent)", // atoms, booleans, labels
  "#164": "var(--danger)", // numbers and other literals
  "#a11": "var(--ok)", // strings
  "#e40": "var(--danger)", // regexps and escapes
  "#00f": "var(--ink)", // definitions
  "#30a": "var(--ink)", // local variables
  "#085": "var(--warn)", // types and namespaces
  "#167": "var(--warn)", // class names
  "#256": "var(--accent)", // special variables and macros
  "#00c": "var(--ink)", // property definitions
  "#940": "var(--muted)", // comments
  "#f00": "var(--danger)", // invalid
};
const tokenHighlightStyle = HighlightStyle.define(
  defaultHighlightStyle.specs.map((spec) =>
    typeof spec.color === "string"
      ? { ...spec, color: TOKEN_COLOURS[spec.color] ?? "var(--ink)" }
      : spec,
  ),
);

/** Matches counted for the find bar; past this the count reads as "999+". */
const COUNT_LIMIT = 999;

function matchCount(state: EditorState) {
  const query = getSearchQuery(state);
  if (!query.valid) return 0;
  let count = 0;
  for (
    const cursor = query.getCursor(state);
    count <= COUNT_LIMIT && !cursor.next().done;
  )
    count++;
  return count;
}

/** The highlighting for a file's name (a path inside a ZIP, an upload's
 * name). */
export function textLanguage(name: string) {
  const path = name.toLowerCase();
  if (/\.(c|h|cpp|cc|cxx|hpp)$/.test(path))
    return { name: "C / C++", extension: cpp() };
  if (/\.java$/.test(path)) return { name: "Java", extension: java() };
  if (/\.py$/.test(path)) return { name: "Python", extension: python() };
  if (/\.r$/.test(path))
    return { name: "R", extension: StreamLanguage.define(r) };
  return { name: t("lms.plainText"), extension: [] };
}
export function TextDocument({ value, name }: { value: string; name: string }) {
  const host = useRef<HTMLDivElement>(null);
  const editor = useRef<EditorView | null>(null);
  /** Where CodeMirror keeps its search panel while that is open: the find bar
   * is drawn there, and the editor keeps its find commands, Ctrl+F and match
   * highlighting. */
  const [panel, setPanel] = useState<HTMLElement | null>(null);
  const [found, setFound] = useState({ term: "", count: 0 });
  const language = useMemo(() => textLanguage(name), [name]);
  const position = useRef({ top: 0, left: 0 });
  // In a layout effect: by the time an ordinary effect is cleaned up, a page
  // being hidden has lost its layout, and the scroll position with it.
  useLayoutEffect(
    () => () => {
      const scroller = editor.current?.scrollDOM;
      if (scroller)
        position.current = {
          top: scroller.scrollTop,
          left: scroller.scrollLeft,
        };
    },
    [value, language],
  );
  useEffect(() => {
    const view = new EditorView({
      parent: host.current!,
      state: EditorState.create({
        doc: value,
        extensions: [
          EditorState.readOnly.of(true),
          EditorView.editable.of(false),
          lineNumbers(),
          highlightActiveLineGutter(),
          search({
            top: true,
            createPanel: () => {
              const dom = document.createElement("div");
              return {
                dom,
                top: true,
                mount: () => setPanel(dom),
                destroy: () => setPanel(null),
              };
            },
          }),
          keymap.of(searchKeymap),
          EditorView.updateListener.of(({ state, transactions }) => {
            if (
              transactions.some(({ effects }) =>
                effects.some((effect) => effect.is(setSearchQuery)),
              )
            )
              setFound({
                term: getSearchQuery(state).search,
                count: matchCount(state),
              });
          }),
          language.extension,
          syntaxHighlighting(tokenHighlightStyle),
          EditorView.contentAttributes.of({
            "aria-label": t("lms.codeDocument", { language: language.name }),
            tabindex: "0",
          }),
          EditorView.theme({
            "&": {
              backgroundColor: "transparent",
              color: "var(--ink)",
              fontSize: "calc(var(--type-row-size) * var(--text))",
            },
            ".cm-content": {
              fontFamily: "var(--mantine-font-family-monospace)",
              padding: "var(--space-9) 0",
            },
            ".cm-line": { padding: "0 var(--space-10) 0 var(--space-8)" },
            ".cm-gutters": {
              backgroundColor: "transparent",
              border: "none",
              color: "var(--muted)",
              padding: "0 var(--space-4)",
            },
            ".cm-activeLineGutter": { backgroundColor: "transparent" },
            ".cm-scroller": {
              overflow: "auto",
              fontFamily: "var(--mantine-font-family-monospace)",
              lineHeight: "1.85",
            },
            ".cm-selectionBackground, &.cm-focused .cm-selectionBackground": {
              backgroundColor: "var(--accent-soft)",
            },
          }),
        ],
      }),
    });
    view.scrollDOM.scrollTop = position.current.top;
    view.scrollDOM.scrollLeft = position.current.left;
    editor.current = view;
    return () => {
      editor.current = null;
      setPanel(null);
      view.destroy();
    };
  }, [value, language]);
  const run = (command: (view: EditorView) => boolean) => {
    if (editor.current) command(editor.current);
  };
  return (
    <div className={styles.lmsTextDocument}>
      <ReaderTools>
        <IconButton
          variant="round"
          label={t("lms.findInDocument")}
          aria-expanded={!!panel}
          onClick={() => run(panel ? closeSearchPanel : openSearchPanel)}
        >
          <Search aria-hidden />
        </IconButton>
      </ReaderTools>
      <Group variant="bar" justify="space-between">
        <Text size="xs" fw={600}>
          {language.name}
        </Text>
        <Text size="xs" c="muted">
          {t("lms.countLines", { count: value.split("\n").length })} · UTF-8
        </Text>
      </Group>
      <div ref={host} />
      {panel &&
        createPortal(
          <FindBar
            term={found.term}
            status={
              !found.term
                ? ""
                : found.count === 0
                  ? t("lms.noMatches")
                  : found.count > COUNT_LIMIT
                    ? `${COUNT_LIMIT}+`
                    : String(found.count)
            }
            disabled={!found.term}
            onTerm={(search) =>
              editor.current?.dispatch({
                effects: setSearchQuery.of(new SearchQuery({ search })),
              })
            }
            onFind={(step) => run(step > 0 ? findNext : findPrevious)}
            onClose={() => run(closeSearchPanel)}
          />,
          panel,
        )}
    </div>
  );
}
