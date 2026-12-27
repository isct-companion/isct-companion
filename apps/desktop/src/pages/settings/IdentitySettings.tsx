import { useState } from "react";
import {
  Row,
  SettingsGroup,
  SettingsHeader,
  Status,
  Toggle,
} from "../../components/forms";
import { Button, Skeleton, UiButton } from "../../components/ui";
import { chooseAction, confirmAction } from "../../components/confirm";
import { t } from "../../i18n";
import { desktopBridge } from "../../platform/native";
import type {
  IdentityAction,
  IdentityAnswer,
} from "../../generated/persistence";
import { MyReviews } from "../course-reviews/MyReviews";
import { identityCall, useIdentityStatus } from "../course-reviews/reviews";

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
  const [keepReviews, setKeepReviews] = useState(false);
  const [deleted, setDeleted] =
    useState<Extract<IdentityAnswer, { kind: "deleted" }>>();
  const run = async (action: IdentityAction) => {
    setPending(action.kind);
    const answer = await identityCall(action);
    setPending(undefined);
    if (answer?.kind === "status") setStatus(answer.status);
    if (answer?.kind === "deleted") setDeleted(answer);
    // A refused sign-in may have changed what this device has.
    if (answer?.kind !== "status") await refresh();
    return answer;
  };
  const enrol = async () => {
    const answer = await run({ kind: "enrol" });
    if (answer?.kind === "status" && answer.status.kind === "ready")
      await offerPastExams();
  };
  const busy = pending !== undefined;
  /** A way out while the browser is open. */
  const cancelButton = (
    <Button
      variant="subtle"
      onClick={() => void identityCall({ kind: "cancelSignIn" })}
    >
      {t("common.cancel")}
    </Button>
  );
  const enrolButton = (
    <>
      <Button
        loading={pending === "enrol"}
        disabled={busy}
        onClick={() => void enrol()}
      >
        {t("identity.enrol")}
      </Button>
      {pending === "enrol" && cancelButton}
    </>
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
  ) : status.kind === "none" ? (
    <>
      <SettingsGroup description={t("identity.enrolNote")}>
        <div className="actions">{enrolButton}</div>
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
          {pending === "replace" && cancelButton}
        </div>
      </SettingsGroup>
    </>
  ) : (
    <>
      <Status tone="ok">{t("identity.ready")}</Status>
      <SettingsGroup footer={t("identity.readyNote")}>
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
      {deleted?.from && (
        <Status tone="ok">
          {t("identity.deleted", { from: deleted.from })}
        </Status>
      )}
      {deleted?.copyLeft && (
        <Status tone="warn">{t("identity.copyLeft")}</Status>
      )}
      {body}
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
