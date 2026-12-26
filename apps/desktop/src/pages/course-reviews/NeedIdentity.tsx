import { Alert, Button } from "../../components/ui";
import { t } from "../../i18n";

/** Shown where reading or writing needs the identity: why, and the way to
 * Settings → Anonymous identity. */
export function NeedIdentity({ openSettings }: { openSettings: () => void }) {
  return (
    <Alert tone="accent" className="reviewNotice">
      <p>{t("courseReviews.needIdentity")}</p>
      <Button variant="subtle" size="compact-sm" onClick={openSettings}>
        {t("courseReviews.setUpIdentity")}
      </Button>
    </Alert>
  );
}
