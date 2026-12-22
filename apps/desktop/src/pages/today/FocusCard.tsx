import {
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";

export type FocusItem = { key: string; color?: string; row: ReactNode };

/** One of Today's two main cards: a short list scrolled up and down, whose
 * middle row is drawn large. It opens on `start`, and returns there when that
 * becomes another item. */
export function FocusCard({
  section,
  title,
  aside,
  items,
  start = 0,
  tinted = false,
  children,
}: {
  section: string;
  title: string;
  aside?: ReactNode;
  items: readonly FocusItem[];
  start?: number;
  /** Takes the middle row's course colour. */
  tinted?: boolean;
  /** Shown in place of an empty list. */
  children: ReactNode;
}) {
  const list = useRef<HTMLUListElement>(null);
  const [middle, setMiddle] = useState(start);
  // Every row has one height (today.css), so the offset names the row.
  const rowHeight = () =>
    (list.current?.firstElementChild as HTMLElement | null)?.offsetHeight || 1;
  const startKey = items[start]?.key;
  useLayoutEffect(() => {
    if (list.current) list.current.scrollTop = start * rowHeight();
    setMiddle(start);
  }, [startKey]); // eslint-disable-line react-hooks/exhaustive-deps
  const shown = Math.min(middle, items.length - 1);
  const color = tinted ? items[shown]?.color : undefined;
  return (
    <section
      className={`focusCard${color ? " tinted" : ""}`}
      style={{ "--course": color } as CSSProperties}
      aria-label={title}
      data-today-section={section}
    >
      <header>
        <h2>{title}</h2>
        {aside}
      </header>
      {items.length ? (
        <ul
          ref={list}
          onScroll={(event) =>
            setMiddle(Math.round(event.currentTarget.scrollTop / rowHeight()))
          }
        >
          {items.map((item, index) => (
            <li key={item.key} data-middle={index === shown || undefined}>
              {item.row}
            </li>
          ))}
        </ul>
      ) : (
        children
      )}
    </section>
  );
}
