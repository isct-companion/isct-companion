import { X } from "lucide-react";
import { Tag } from "../../components/ui";
import { t } from "../../i18n";

/** A chosen value with a × that takes it back. */
export function RemovableTag({
  label,
  remove,
  removeLabel = t("common.remove"),
  disabled,
}: {
  label: string;
  remove: () => void;
  removeLabel?: string;
  disabled?: boolean;
}) {
  return (
    <Tag className="reviewRemovable">
      {label}
      <button
        type="button"
        aria-label={`${removeLabel} ${label}`}
        disabled={disabled}
        onClick={remove}
      >
        <X size={12} strokeWidth={2} aria-hidden />
      </button>
    </Tag>
  );
}
