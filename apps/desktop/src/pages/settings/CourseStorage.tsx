import { errorText } from "../../lib/error-text";
import { useEffect, useState } from "react";
import { t } from "../../i18n";
import { Button, Group, Text } from "@mantine/core";
import { Row } from "./parts";
import {
  chooseStorage,
  storageInfo,
  type StorageInfo,
} from "../../api/course-storage";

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
            <Text inherit c="ink">
              {info.root}
            </Text>
          )}
          {t("settings.courseStorage.changingItOnlyAffectsNew")}
          {error && (
            <Text inherit c="danger" role="alert">
              {error}
            </Text>
          )}
        </>
      }
    >
      <Group gap="space4" justify="flex-end">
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
      </Group>
    </Row>
  );
}
