import { UiButton } from "../../components/ui";
import { Row, SettingsGroup } from "../../components/forms";
import { t, type MessageKey } from "../../i18n";
import { formatDay } from "../../lib/civil-date";
import { errorText } from "../../lib/error-text";
import { useScheduleQuery } from "../../platform/core-query";
import { workspaceActions } from "../../store/workspace";
import type { SyncConflict, SyncValue } from "../../generated/persistence";

/** The fields two devices both changed, while the person chose to be asked:
 * Core lists them and the newer value stays in use until one is picked. */
export function SyncConflicts({
  locale,
  notify,
}: {
  locale: string;
  notify: (message: string) => void;
}) {
  const conflicts =
    useScheduleQuery<SyncConflict[]>({ kind: "syncConflicts" }).value ?? [];
  if (conflicts.length === 0) return null;
  const keep = ({ table, id, unit }: SyncConflict, edit: string) =>
    workspaceActions
      .mutate({ kind: "resolveSyncConflict", table, id, unit, edit })
      .catch((error) => notify(errorText(error) ?? t("common.unknownError")));
  return (
    <SettingsGroup
      title="syncConflicts.title"
      footer={t("syncConflicts.footer")}
    >
      {conflicts.map((conflict) => (
        <Row
          key={[conflict.table, conflict.id, conflict.unit].join("/")}
          group
          titleText={[
            conflict.subject,
            t(`syncConflicts.field.${conflict.field}` as MessageKey),
          ]
            .filter(Boolean)
            .join(" · ")}
        >
          <div className="syncChoices">
            {conflict.choices.map((choice, index) => (
              <UiButton
                key={choice.edit}
                className="button small"
                onClick={() => void keep(conflict, choice.edit)}
              >
                <span>
                  <Value value={choice.value} />
                  <small>
                    {[
                      t(
                        choice.thisDevice
                          ? "syncConflicts.thisDevice"
                          : "syncConflicts.otherDevice",
                      ),
                      formatDay(choice.at, locale, { time: true }),
                      index === 0 && t("syncConflicts.inUse"),
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                  </small>
                </span>
              </UiButton>
            ))}
          </div>
        </Row>
      ))}
    </SettingsGroup>
  );
}

function Value({ value }: { value: SyncValue }) {
  switch (value.kind) {
    case "text":
      return <b>{value.text}</b>;
    case "color":
      return (
        <i
          className="syncColor"
          style={{ background: value.color }}
          role="img"
          aria-label={value.color}
        />
      );
    case "named":
      return <b>{t(`syncConflicts.value.${value.name}` as MessageKey)}</b>;
    case "unshown":
      return null;
  }
}
