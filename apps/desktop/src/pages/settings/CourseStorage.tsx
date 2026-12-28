import { errorText } from "../../lib/error-text";
import { useEffect, useState } from "react";
import { t } from "../../i18n";
import { Button } from "@mantine/core";
import { Row } from "../../components/forms";
import {
  chooseStorage,
  storageInfo,
  type StorageInfo,
} from "../../platform/course-storage";
import styles from "./settings.module.scss";
import forms from "../../components/forms.module.scss";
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
          {info?.root && (
            <span className={styles.settingsPath}>{info.root}</span>
          )}
          {t("settings.courseStorage.changingItOnlyAffectsNew")}
          {error && (
            <span role="alert" className={styles.danger}>
              {error}
            </span>
          )}
        </>
      }
    >
      <div className={forms.actions}>
        {info?.canChoose && (
          <Button
            variant="light"
            disabled={busy}
            onClick={() => void choose(false)}
          >
            {t("settings.courseStorage.chooseFolder")}
          </Button>
        )}
        {info?.custom && (
          <Button
            variant="subtle"
            disabled={busy}
            onClick={() => void choose(true)}
          >
            {t("settings.courseStorage.useDocuments")}
          </Button>
        )}
      </div>
    </Row>
  );
}
