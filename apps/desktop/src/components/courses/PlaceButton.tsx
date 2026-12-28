import type { LucideIcon } from "lucide-react";
import { Button } from "@mantine/core";

/** One place a course is open at (Lectures, its past exams, LMS …), with the
 * icon that place has elsewhere. Where the row is narrow, its own CSS keeps
 * the icon only; the full name stays as the label and tooltip. */
export function PlaceButton({
  icon: Icon,
  label,
  title = label,
  pressed,
  open,
}: {
  icon: LucideIcon;
  label: string;
  title?: string;
  /** Whether what it opens is on screen, for a place beside this row. */
  pressed?: boolean;
  open: () => void;
}) {
  return (
    <Button
      variant="subtle"
      className="placeButton"
      leftSection={<Icon size={14} strokeWidth={1.75} aria-hidden />}
      aria-label={title}
      aria-pressed={pressed}
      title={title}
      onClick={open}
    >
      <span className="placeLabel">{label}</span>
    </Button>
  );
}
