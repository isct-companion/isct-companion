import type { LucideIcon } from "lucide-react";
import { Tooltip, UiButton } from "../../components/ui";

/** A toolbar action's words, and the icon (or short word) they fold into
 * when the bar is narrow: `foldEarly` actions fold first, `foldLate` ones
 * only at half a screen (`.timetableBar` in styles.css). */
export function BarLabel({
  icon: Icon,
  short,
  text,
}: {
  icon?: LucideIcon;
  short?: string;
  text: string;
}) {
  return (
    <>
      {Icon ? (
        <Icon className="barShort" size={14} aria-hidden />
      ) : (
        <span className="barShort">{short}</span>
      )}
      <span className="barFull">{text}</span>
    </>
  );
}

/** A toolbar button that folds into its icon. It carries its words as its
 * name and hint either way. */
export function BarButton({
  icon,
  label,
  hint = label,
  fold,
  onClick,
}: {
  icon: LucideIcon;
  label: string;
  hint?: string;
  fold: "foldEarly" | "foldLate";
  onClick: () => void;
}) {
  return (
    <Tooltip label={hint}>
      <UiButton
        className={`button ${fold}`}
        aria-label={label}
        onClick={onClick}
      >
        <BarLabel icon={icon} text={label} />
      </UiButton>
    </Tooltip>
  );
}
