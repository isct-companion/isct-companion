import { cx } from "./layout";

/** Work under way, of unknown length: a small turning ring. Whoever shows it
 * says what is loading in words. */
export const Spinner = ({
  className,
  size,
}: {
  className?: string;
  /** Pixels across; the ring's own small size when left out. */
  size?: number;
}) => (
  <i
    className={cx("uiSpinner", className)}
    style={size ? { width: size, height: size } : undefined}
    aria-hidden
  />
);
