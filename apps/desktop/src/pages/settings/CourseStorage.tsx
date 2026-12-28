import { errorText } from "../../lib/error-text";
import { useEffect, useState } from "react";
import { t } from "../../i18n";
import { UiButton } from "../../components/ui";
import { Row } from "../../components/forms";
import {
  chooseStorage,
  storageInfo,
  type StorageInfo,
} from "../../platform/course-storage";
export function CourseStorage() {
  const [info, setInfo] = useState<StorageInfo>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    void storageInfo()
      .then(setInfo)
      .catch((e) => setError(errorText(e)));
  }, []);
  const choose = async (reset: boolean) => {
    setBusy(true);
    setError("");
    try {
      setInfo(await chooseStorage(reset));
      dispatchEvent(new Event("course-storage-changed"));
    } catch (error) {
      setError(errorText(error));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Row
      id="folder"
      group
      title="settings.courseStorage.courseFolder"
      hint={
        <>
          {info?.root && <span className="settingsPath">{info.root}</span>}
          {t("settings.courseStorage.changingItOnlyAffectsNew")}
          {error && (
            <span role="alert" className="danger">
              {error}
            </span>
          )}
        </>
      }
    >
      <div className="actions">
        {info?.canChoose && (
          <UiButton
            className="button small"
            disabled={busy}
            onClick={() => void choose(false)}
          >
            {t("settings.courseStorage.chooseFolder")}
          </UiButton>
        )}
        {info?.custom && (
          <UiButton
            className="textButton"
            disabled={busy}
            onClick={() => void choose(true)}
          >
            {t("settings.courseStorage.useDocuments")}
          </UiButton>
        )}
      </div>
    </Row>
  );
}
