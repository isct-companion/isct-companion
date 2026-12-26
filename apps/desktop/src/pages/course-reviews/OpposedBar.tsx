import type { OpposedRow } from "../../generated/persistence";
import { tagLabel } from "./reviews";

const at = (part: number) => `${part * 100}%`;

/** Opposite answers on one bar around its centre line, each with its count.
 * Core gives the places. */
export function OpposedBar({ row }: { row: OpposedRow }) {
  const { left, middle, right } = row;
  const said = [left, middle, right].filter((part) => part && part.count > 0);
  return (
    <span
      className="reviewBar"
      role="img"
      aria-label={said
        .map((part) => `${tagLabel(part!.tag)} ${part!.count}`)
        .join(", ")}
    >
      {left.count > 0 && (
        <i
          data-side="left"
          style={{
            right: at(1 - left.start - left.length),
            width: at(left.length),
          }}
        >
          {left.count}
        </i>
      )}
      {middle && (
        <i
          data-side="middle"
          style={{ left: at(middle.start), width: at(middle.length) }}
        >
          {middle.count}
        </i>
      )}
      {right.count > 0 && (
        <i
          data-side="right"
          style={{ left: at(right.start), width: at(right.length) }}
        >
          {right.count}
        </i>
      )}
    </span>
  );
}
