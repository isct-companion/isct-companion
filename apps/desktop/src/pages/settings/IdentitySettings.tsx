import { useState } from "react";
import {
  Row,
  SettingsGroup,
  SettingsHeader,
  Status,
  Toggle,
} from "../../components/forms";
import {
  Button,
  Modal,
  PasswordInput,
  Skeleton,
  Stack,
  Text,
  UiButton,
} from "../../components/ui";
import { chooseAction, confirmAction } from "../../components/confirm";
import {
  SecretCopyButton,
  useSavedSecret,
} from "../../components/saved-secret";
import { t } from "../../i18n";
import { desktopBridge } from "../../platform/native";
import type { IdentityAction } from "../../generated/persistence";
import { MyReviews } from "../course-reviews/MyReviews";
import { identityCall, useIdentityStatus } from "../course-reviews/reviews";
// The QR code is shown like the OTP setup's (`otpQr`).
import "../../components/otp-setup-input.css";

/** After a first enrol, the past exams service is offered once when it is
 * not connected; yes starts its own sign-in. */
async function offerPastExams() {
  const run = desktopBridge?.examShare;
  if (!run) return;
  const account = await run({ kind: "account" }).catch(() => undefined);
  if (account?.kind !== "account" || account.value.status === "connected")
    return;
  const choice = await chooseAction(t("identity.pastExamsOffer"), [
    { id: "no", label: t("common.cancel"), variant: "subtle" },
    { id: "yes", label: t("examShare.connect") },
  ]);
  if (choice === "yes") await run({ kind: "connect" }).catch(() => undefined);
}

/** Settings → Anonymous identity: Core says where this device stands; each
 * state offers what can be done next. */
export function IdentitySettings({ openMine }: { openMine: () => void }) {
  const { status, setStatus, refresh } = useIdentityStatus(true);
  const [pending, setPending] = useState<IdentityAction["kind"]>();
  const [phrase, setPhrase] = useState("");
  const [keepReviews, setKeepReviews] = useState(false);
  const [deleted, setDeleted] = useState<string>();
  const run = async (action: IdentityAction) => {
    setPending(action.kind);
    const answer = await identityCall(action);
    setPending(undefined);
    if (answer?.kind === "status") setStatus(answer.status);
    if (answer?.kind === "deleted") {
      setDeleted(answer.from);
      await refresh();
    }
    return answer;
  };
  const enrol = async () => {
    const answer = await run({ kind: "enrol" });
    if (answer?.kind === "status" && answer.status.kind === "ready")
      await offerPastExams();
  };
  const busy = pending !== undefined;
  const enrolButton = (
    <Button
      loading={pending === "enrol"}
      disabled={busy}
      onClick={() => void enrol()}
    >
      {t("identity.enrol")}
    </Button>
  );
  const body = !status ? (
    <Skeleton count={3} />
  ) : status.kind === "unavailable" ? (
    <Status tone="idle">{t("identity.unavailable")}</Status>
  ) : status.kind === "enrolling" ? (
    <SettingsGroup>
      <Status tone="warn" action={enrolButton}>
        {t("identity.enrolling")}
      </Status>
    </SettingsGroup>
  ) : status.kind === "waiting" ? (
    <Status tone="idle">{t("identity.waiting", { from: status.from })}</Status>
  ) : status.kind === "none" ? (
    <>
      <SettingsGroup description={t("identity.enrolNote")}>
        <div className="actions">{enrolButton}</div>
      </SettingsGroup>
      {status.synced && (
        <SettingsGroup description={t("identity.syncedNote")}>
          <div className="actions">
            <Button
              variant="default"
              loading={pending === "useSynced"}
              disabled={busy}
              onClick={() => void run({ kind: "useSynced" })}
            >
              {t("identity.useSynced")}
            </Button>
          </div>
        </SettingsGroup>
      )}
      <SettingsGroup title="identity.restore">
        <Row id="identity-restore" title="identity.restore" group>
          <PasswordInput
            aria-label={t("identity.restore")}
            placeholder={t("identity.restorePlaceholder")}
            autoComplete="off"
            autoCapitalize="none"
            value={phrase}
            disabled={busy}
            onChange={(event) => setPhrase(event.currentTarget.value)}
          />
          <Button
            variant="default"
            loading={pending === "restore"}
            disabled={busy || !phrase.trim()}
            onClick={async () => {
              if ((await run({ kind: "restore", phrase }))?.kind === "status")
                setPhrase("");
            }}
          >
            {t("common.restore")}
          </Button>
        </Row>
      </SettingsGroup>
      <SettingsGroup tone="danger" footer={t("identity.lostNote")}>
        <div className="actions">
          <Button
            variant="light"
            color="red"
            loading={pending === "replace"}
            disabled={busy}
            onClick={async () => {
              if (
                await confirmAction(t("identity.lostNote"), t("identity.lost"))
              )
                await run({ kind: "replace" });
            }}
          >
            {t("identity.lost")}
          </Button>
        </div>
      </SettingsGroup>
    </>
  ) : (
    <>
      <Status tone="ok">{t("identity.ready")}</Status>
      <SettingsGroup
        title="identity.transfer"
        footer={status.registered ? t("identity.secretWarning") : undefined}
      >
        {status.registered ? (
          <Transfer />
        ) : (
          <Text size="sm" c="dimmed">
            {t("identity.phraseNotYet")}
          </Text>
        )}
      </SettingsGroup>
      <SettingsGroup>
        <Row id="my-reviews" title="courseReviews.mine" group>
          <UiButton className="textButton" onClick={openMine}>
            ›
          </UiButton>
        </Row>
      </SettingsGroup>
      <SettingsGroup
        title="identity.delete"
        tone="danger"
        footer={t("identity.deleteNote")}
      >
        <Row id="identity-keep-reviews" title="identity.deleteKeepReviews">
          <Toggle
            checked={keepReviews}
            disabled={busy}
            onChange={setKeepReviews}
          />
        </Row>
        <div className="actions">
          <Button
            variant="light"
            color="red"
            loading={pending === "delete"}
            disabled={busy}
            onClick={async () => {
              if (
                await confirmAction(
                  t("identity.deleteNote"),
                  t("identity.delete"),
                )
              )
                await run({ kind: "delete", keepReviews });
            }}
          >
            {t("identity.delete")}
          </Button>
        </div>
      </SettingsGroup>
    </>
  );
  return (
    <>
      <SettingsHeader title="identity.title" description="identity.intro" />
      {deleted && (
        <Status tone="ok">{t("identity.deleted", { from: deleted })}</Status>
      )}
      {body}
    </>
  );
}

/** The QR code and the recovery words, each read only after the device's
 * owner check and hidden again when the window is hidden. */
function Transfer() {
  const qr = useSavedSecret("identity-qr");
  const words = useSavedSecret("identity-phrase");
  return (
    <>
      <div className="actions">
        <Button
          variant="default"
          loading={qr.busy}
          onClick={() => void qr.show()}
        >
          {t("identity.showQr")}
        </Button>
        <Button
          variant="default"
          loading={words.busy}
          onClick={() => void words.show()}
        >
          {t("identity.showPhrase")}
        </Button>
      </div>
      {qr.value && (
        <Modal opened centered onClose={qr.hide} title={t("identity.showQr")}>
          <Stack gap="space-5" align="center">
            <img
              className="otpQr"
              alt={t("identity.showQr")}
              src={`data:image/svg+xml;charset=utf-8,${encodeURIComponent(qr.value)}`}
            />
            <Text size="xs" c="dimmed">
              {t("identity.secretWarning")}
            </Text>
          </Stack>
        </Modal>
      )}
      {words.value && (
        <Modal
          opened
          centered
          onClose={words.hide}
          title={t("identity.showPhrase")}
        >
          <Stack gap="space-5">
            <div className="identityWords">
              <code data-trace-sensitive>{words.value}</code>
              <SecretCopyButton
                copied={words.copied}
                disabled={words.busy}
                onCopy={() => void words.copy()}
              />
            </div>
            <Text size="xs" c="dimmed">
              {t("identity.secretWarning")}
            </Text>
          </Stack>
        </Modal>
      )}
    </>
  );
}

/** Settings → Anonymous identity → My reviews. */
export function MyReviewsSettings({ back }: { back: () => void }) {
  const { status } = useIdentityStatus(true);
  return (
    <>
      <UiButton className="textButton settingsBack" onClick={back}>
        ‹ {t("identity.title")}
      </UiButton>
      <MyReviews
        ready={status && status.kind === "ready"}
        openSettings={back}
      />
    </>
  );
}
