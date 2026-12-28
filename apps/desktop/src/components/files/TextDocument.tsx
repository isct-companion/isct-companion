import { Search } from "lucide-react";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { EditorState } from "@codemirror/state";
import {
  EditorView,
  lineNumbers,
  highlightActiveLineGutter,
  keymap,
  type Panel,
} from "@codemirror/view";
import {
  closeSearchPanel,
  findNext,
  findPrevious,
  getSearchQuery,
  openSearchPanel,
  search,
  searchKeymap,
  searchPanelOpen,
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
import { Tooltip } from "../ui";
import "./text-document.scss";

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

/** Matches counted for the panel; past this the count reads as "999+". */
const COUNT_LIMIT = 999;

function matchCount(view: EditorView) {
  const query = getSearchQuery(view.state);
  if (!query.valid) return 0;
  let count = 0;
  for (
    const cursor = query.getCursor(view.state);
    count <= COUNT_LIMIT && !cursor.next().done;
  )
    count++;
  return count;
}

/**
 * CodeMirror's search behind a small box floating at the code's top right:
 * the editor keeps its find commands, ⌘F and match highlighting.
 */
function searchPanel(view: EditorView): Panel {
  const dom = document.createElement("div");
  dom.className = "lmsCodeSearch";
  dom.setAttribute("role", "search");
  const input = document.createElement("input");
  input.setAttribute("main-field", "true");
  input.setAttribute("aria-label", t("lms.findInDocument"));
  input.placeholder = t("lms.findInDocument");
  input.value = getSearchQuery(view.state).search;
  const count = document.createElement("span");
  count.setAttribute("role", "status");
  const button = (label: string, icon: string, run: () => void) => {
    const element = document.createElement("button");
    element.type = "button";
    element.title = label;
    element.setAttribute("aria-label", label);
    element.innerHTML = icon;
    element.addEventListener("click", run);
    return element;
  };
  const arrow = (flip: boolean) =>
    `<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"${flip ? ' style="transform:scaleY(-1)"' : ""}><path d="m6 15 6-6 6 6"/></svg>`;
  const showCount = () => {
    const total = input.value ? matchCount(view) : 0;
    count.textContent = !input.value
      ? ""
      : total === 0
        ? t("lms.noMatches")
        : total > COUNT_LIMIT
          ? `${COUNT_LIMIT}+`
          : String(total);
  };
  input.addEventListener("input", () => {
    view.dispatch({
      effects: setSearchQuery.of(new SearchQuery({ search: input.value })),
    });
    showCount();
  });
  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      (event.shiftKey ? findPrevious : findNext)(view);
    } else if (event.key === "Escape") {
      event.preventDefault();
      closeSearchPanel(view);
    }
  });
  dom.append(
    input,
    count,
    button(t("lms.findPrevious"), arrow(false), () => findPrevious(view)),
    button(t("lms.findNext"), arrow(true), () => findNext(view)),
    button(t("lms.closeSearch"), "×", () => closeSearchPanel(view)),
  );
  return {
    dom,
    top: true,
    mount: () => {
      input.select();
      showCount();
    },
  };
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
  const [searching, setSearching] = useState(false);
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
          search({ top: true, createPanel: searchPanel }),
          keymap.of(searchKeymap),
          EditorView.updateListener.of((update) =>
            setSearching(searchPanelOpen(update.state)),
          ),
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
              fontSize: "13px",
              padding: "var(--space-8) 0",
            },
            ".cm-content": {
              fontFamily:
                '"SFMono-Regular", Consolas, "Liberation Mono", monospace',
              padding: "var(--space-2) 0",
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
              fontFamily:
                '"SFMono-Regular", Consolas, "Liberation Mono", monospace',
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
      setSearching(false);
      view.destroy();
    };
  }, [value, language]);
  return (
    <div className="lmsTextDocument">
      <div className="lmsTextMeta">
        <span>{language.name}</span>
        <span>
          {t("lms.countLines", { count: value.split("\n").length })} · UTF-8
        </span>
      </div>
      <div className="lmsTextCode">
        {!searching && (
          <Tooltip label={t("lms.findInDocument")}>
            <button
              type="button"
              className="lmsCodeSearchOpen"
              aria-label={t("lms.findInDocument")}
              onClick={() => editor.current && openSearchPanel(editor.current)}
            >
              <Search
                size={14}
                strokeWidth={1.75}
                aria-hidden="true"
                focusable="false"
              />
            </button>
          </Tooltip>
        )}
        <div ref={host} />
      </div>
    </div>
  );
}
