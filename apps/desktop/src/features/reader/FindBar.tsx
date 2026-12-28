import { CloseButton, Group, Text, TextInput } from "@mantine/core";
import { ChevronDown, ChevronUp } from "lucide-react";
import { IconButton } from "../../components/ui";
import { t } from "../../i18n";
import styles from "./reader.module.scss";

/** Finding a word in the open document: Enter for the next match,
 * Shift+Enter for the previous one, Escape to close. */
export function FindBar({
  term,
  status,
  disabled,
  onTerm,
  onFind,
  onClose,
}: {
  term: string;
  /** Where the match is, or how many there are. */
  status: string;
  disabled: boolean;
  onTerm: (term: string) => void;
  /** Goes to the next (1) or the previous (-1) match. */
  onFind: (step: 1 | -1) => void;
  onClose: () => void;
}) {
  return (
    <Group
      component="form"
      variant="bar"
      wrap="nowrap"
      className={styles.findBar}
      role="search"
      onSubmit={(event) => {
        event.preventDefault();
        if (!disabled) onFind(1);
      }}
    >
      <TextInput
        flex={1}
        miw={90}
        variant="unstyled"
        autoFocus
        // CodeMirror gives its panel's field focus by this name.
        main-field="true"
        aria-label={t("lms.findInDocument")}
        placeholder={t("lms.findInDocument")}
        value={term}
        onChange={(event) => onTerm(event.currentTarget.value)}
        onFocus={(event) => event.currentTarget.select()}
        onKeyDown={(event) => {
          if (event.key === "Escape") {
            event.preventDefault();
            onClose();
          } else if (event.key === "Enter" && event.shiftKey) {
            event.preventDefault();
            if (!disabled) onFind(-1);
          }
        }}
      />
      <Text component="span" size="sm" c="muted" role="status">
        {status}
      </Text>
      <IconButton
        label={t("lms.findPrevious")}
        disabled={disabled}
        onClick={() => onFind(-1)}
      >
        <ChevronUp size={16} aria-hidden />
      </IconButton>
      <IconButton type="submit" label={t("lms.findNext")} disabled={disabled}>
        <ChevronDown size={16} aria-hidden />
      </IconButton>
      <CloseButton aria-label={t("lms.closeSearch")} onClick={onClose} />
    </Group>
  );
}
