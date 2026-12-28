import type { ReactNode } from "react";
import { Library, Trash2 } from "lucide-react";
import { Button, EmptyState, Badge, Tooltip } from "@mantine/core";
import { ErrorBanner, Skeleton } from "../../components/ui";
import { confirmAction } from "../../components/confirm";
import { t } from "../../i18n";
import type { ExamDocument, ExamLibrary } from "../../generated/persistence";
import {
  Row,
  Workspace,
  documentOccasion,
  roleName,
  subjectLabel,
  teacherLine,
  type ViewProps,
} from "./ExamList";
import { refreshLibrary, showLibrary } from "./exam-queries";
import clsx from "clsx";
import styles from "./exams-page.module.scss";

export function LibraryList({
  call,
  open,
  opening,
  reading,
  pane,
  library,
  failed,
  closeReader,
}: ViewProps & {
  library?: ExamLibrary;
  failed: boolean;
  closeReader: (id: string) => void;
}) {
  const remove = (kind: "removeDownload" | "deleteSubmission", id: string) => {
    const label = t(
      kind === "deleteSubmission"
        ? "examShare.deleteSubmission"
        : "examShare.removeDownload",
    );
    return (
      <Tooltip label={label}>
        <Button
          variant="subtle"
          color="muted"
          size="compact-sm"
          className={styles.examRowTool}
          aria-label={label}
          onClick={async () => {
            if (!(await confirmAction(label, t("common.delete")))) return;
            const answer = await call({ kind, id });
            if (answer?.kind === "library") {
              closeReader(id);
              void showLibrary(answer.value);
            }
          }}
        >
          <Trash2 size={15} strokeWidth={1.75} aria-hidden />
        </Button>
      </Tooltip>
    );
  };
  const section = (
    key: "saved" | "downloaded" | "submitted",
    items: ExamDocument[],
    removal?: "removeDownload" | "deleteSubmission",
  ) =>
    items.length > 0 && (
      <section key={key}>
        <h2 className={styles.examListHeading}>{t(`examShare.${key}`)}</h2>
        <ul className={styles.examList}>
          {items.map((document) => (
            <DocumentRow
              key={document.id}
              document={document}
              open={open}
              opening={opening}
              current={reading === document.id}
              trailing={removal && remove(removal, document.id)}
            />
          ))}
        </ul>
      </section>
    );

  const empty =
    library &&
    !library.saved.length &&
    !library.downloaded.length &&
    !library.submitted.length;
  return (
    <Workspace>
      <div className={styles.examPane}>
        <div className={styles.scroll}>
          {failed && !library ? (
            <ErrorBanner onRetry={refreshLibrary}>
              {t("examShare.loadFailed")}
            </ErrorBanner>
          ) : !library ? (
            <Skeleton count={6} />
          ) : (
            <>
              {library.offline && (
                <ErrorBanner onRetry={refreshLibrary}>
                  {t("examShare.libraryUnavailable")}
                </ErrorBanner>
              )}
              {empty ? (
                <EmptyState
                  size="sm"
                  icon={<Library />}
                  description={t("examShare.emptyLibrary")}
                />
              ) : (
                <>
                  {section("saved", library.saved)}
                  {section("downloaded", library.downloaded, "removeDownload")}
                  {section("submitted", library.submitted, "deleteSubmission")}
                </>
              )}
            </>
          )}
        </div>
      </div>
      <div className={clsx(styles.examPane, styles.examDetail)}>
        {pane || (
          <EmptyState
            icon={<Library />}
            description={t("examShare.pickDocument")}
          />
        )}
      </div>
    </Workspace>
  );
}

function DocumentRow({
  document,
  open,
  opening,
  current,
  trailing,
}: {
  document: ExamDocument;
  open: (id: string) => void;
  opening?: string;
  current?: boolean;
  trailing?: ReactNode;
}) {
  return (
    <Row
      title={
        <>
          {document.subjects.map(subjectLabel).join(" / ")}
          {document.role && (
            <Badge color={document.role === "answer" ? "ok" : "muted"}>
              {roleName(document.role, document.roleText)}
            </Badge>
          )}
        </>
      }
      meta={[
        [document.academicYear, documentOccasion(document)]
          .filter(Boolean)
          .join(" "),
        teacherLine(document),
        document.note,
      ]
        .filter(Boolean)
        .join(" · ")}
      current={current}
      pending={opening === document.id}
      onClick={() => open(document.id)}
      trailing={trailing}
    />
  );
}
