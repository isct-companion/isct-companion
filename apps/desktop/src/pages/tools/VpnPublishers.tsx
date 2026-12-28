import { Pencil } from "lucide-react";
import { useState, type FormEvent } from "react";
import { t } from "../../i18n";
import { ActionIcon, Button, Popover, TextInput } from "@mantine/core";
import { RemovablePill } from "../../components/ui";
import type { VpnStatus } from "../../platform/desktop-bridge";
import styles from "./tools.module.scss";

/**
 * The publisher sites the campus VPN carries, edited from a pencil beside
 * the card's route line. Core normalizes what is typed (a pasted article
 * address becomes its host), so an entry that does not show up afterwards
 * is one it could not read or already had.
 */
export function VpnPublishers({
  publishers,
  isDefault,
  onChange,
}: {
  publishers: string[];
  isDefault: boolean;
  onChange: (list: string[] | undefined) => Promise<VpnStatus | undefined>;
}) {
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState("");
  const [invalid, setInvalid] = useState(false);
  const [busy, setBusy] = useState(false);

  const change = async (list: string[] | undefined) => {
    setBusy(true);
    try {
      return await onChange(list);
    } finally {
      setBusy(false);
    }
  };

  const add = async (event: FormEvent) => {
    event.preventDefault();
    if (!draft.trim()) {
      setInvalid(true);
      return;
    }
    const next = await change([...publishers, draft]);
    if (next && (next.publishers?.length ?? 0) > publishers.length) {
      setDraft("");
      setInvalid(false);
    } else setInvalid(true);
  };

  return (
    <Popover opened={open} onChange={setOpen} position="bottom-end" width={300}>
      <Popover.Target>
        <ActionIcon
          className={styles.toolCardEdit}
          size="sm"
          color="accent"
          aria-label={t("tools.campusWifi.vpnEditPublishers")}
        >
          <Pencil aria-hidden size={13} strokeWidth={1.75} />
        </ActionIcon>
      </Popover.Target>
      <Popover.Dropdown className={styles.vpnPublishers}>
        <h4>{t("tools.campusWifi.vpnPublishersTitle")}</h4>
        <p>{t("tools.campusWifi.vpnPublishersHint")}</p>
        <ul>
          {publishers.map((host) => (
            <RemovablePill
              key={host}
              component="li"
              disabled={busy}
              removeLabel={t("tools.campusWifi.vpnPublisherRemove", { host })}
              onRemove={() =>
                void change(publishers.filter((entry) => entry !== host))
              }
            >
              {host}
            </RemovablePill>
          ))}
        </ul>
        <form onSubmit={(event) => void add(event)}>
          <TextInput
            value={draft}
            placeholder="nature.com"
            aria-invalid={invalid || undefined}
            onChange={(event) => {
              setDraft(event.currentTarget.value);
              setInvalid(false);
            }}
          />
          <Button variant="light" type="submit" disabled={busy}>
            {t("tools.campusWifi.vpnPublisherAdd")}
          </Button>
        </form>
        {invalid && (
          <p className={styles.vpnPublishersError} role="alert">
            {t("tools.campusWifi.vpnPublisherInvalid")}
          </p>
        )}
        {!isDefault && (
          <Button
            className={styles.vpnPublishersReset}
            variant="subtle"
            disabled={busy}
            onClick={() => void change(undefined)}
          >
            {t("tools.campusWifi.vpnPublishersReset")}
          </Button>
        )}
      </Popover.Dropdown>
    </Popover>
  );
}
