import { BookOpen, FileText } from "lucide-react";
import { Button, EmptyState } from "@mantine/core";
import { ExternalLink } from "../../components/ExternalLink";
import { desktopBridge } from "../../api/desktop-bridge";
import { notify } from "../../stores/notifications";
import { t } from "../../i18n";
import type { ExamAccount, ExamSitePages } from "../../generated/persistence";

export type GateAction = "connect" | "acceptTerms" | "decline";

/** Everything before a usable session: sign in, the terms, or why not.
 * `pending` is the action running; while it runs no other starts. */
export function AccountGate({
  account,
  site,
  pending,
  run,
}: {
  account: ExamAccount;
  site?: ExamSitePages;
  pending?: GateAction;
  run: (action: GateAction) => void;
}) {
  if (account.status === "unsupported")
    return (
      <EmptyState
        size="sm"
        role="alert"
        description={t("error.exam-share-unsupported")}
      />
    );
  if (account.status === "needsConsent")
    return (
      <EmptyState
        size="sm"
        icon={<FileText />}
        description={t("examShare.consentHint")}
      >
        {site && (
          <span>
            <ExternalLink href={site.terms}>
              {t("examShare.terms")}
            </ExternalLink>
            {" · "}
            <ExternalLink href={site.privacy}>
              {t("examShare.privacy")}
            </ExternalLink>
          </span>
        )}
        <Button
          loading={pending === "acceptTerms"}
          disabled={!!pending}
          onClick={() => run("acceptTerms")}
        >
          {t("examShare.accept")}
        </Button>
        <Button
          variant="subtle"
          color="muted"
          loading={pending === "decline"}
          disabled={!!pending}
          onClick={() => run("decline")}
        >
          {t("examShare.decline")}
        </Button>
      </EmptyState>
    );
  // Only signing in shows here: a refusal that just ended is not one.
  const connecting = pending === "connect";
  return (
    <EmptyState
      size="sm"
      icon={<BookOpen />}
      description={t(
        connecting ? "examShare.connectingHint" : "examShare.connectHint",
      )}
    >
      <Button loading={connecting} onClick={() => run("connect")}>
        {t("examShare.connect")}
      </Button>
      {connecting && (
        <Button
          variant="subtle"
          color="muted"
          onClick={() =>
            void desktopBridge
              ?.examShare?.({ kind: "cancelConnect" })
              .catch((failure) => notify.error(failure))
          }
        >
          {t("common.cancel")}
        </Button>
      )}
    </EmptyState>
  );
}
