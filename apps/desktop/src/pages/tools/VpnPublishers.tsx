import { Pencil } from "lucide-react";
import { useState, type FormEvent } from "react";
import { t } from "../../i18n";
import {
  ActionIcon,
  Button,
  Group,
  Popover,
  Stack,
  Text,
  TextInput,
  Title,
} from "@mantine/core";
import { RemovablePill } from "../../components/ui";
import type { VpnStatus } from "../../api/desktop-bridge";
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
          size="sm"
          color="accent"
          aria-label={t("tools.campusWifi.vpnEditPublishers")}
        >
          <Pencil size={14} aria-hidden />
        </ActionIcon>
      </Popover.Target>
      <Popover.Dropdown>
        <Stack gap="space4">
          <div>
            <Title order={4}>{t("tools.campusWifi.vpnPublishersTitle")}</Title>
            <Text size="sm" c="muted">
              {t("tools.campusWifi.vpnPublishersHint")}
            </Text>
          </div>
          <Group component="ul" gap="space2" className={styles.publishers}>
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
          </Group>
          <Group
            component="form"
            gap="space3"
            align="flex-start"
            wrap="nowrap"
            onSubmit={(event) => void add(event)}
          >
            <TextInput
              size="xs"
              flex={1}
              aria-label={t("tools.campusWifi.vpnPublishersTitle")}
              value={draft}
              placeholder="nature.com"
              error={invalid && t("tools.campusWifi.vpnPublisherInvalid")}
              errorProps={{ role: "alert" }}
              onChange={(event) => {
                setDraft(event.currentTarget.value);
                setInvalid(false);
              }}
            />
            <Button variant="light" type="submit" disabled={busy}>
              {t("tools.campusWifi.vpnPublisherAdd")}
            </Button>
          </Group>
          {!isDefault && (
            <Button
              mr="auto"
              variant="subtle"
              disabled={busy}
              onClick={() => void change(undefined)}
            >
              {t("tools.campusWifi.vpnPublishersReset")}
            </Button>
          )}
        </Stack>
      </Popover.Dropdown>
    </Popover>
  );
}
