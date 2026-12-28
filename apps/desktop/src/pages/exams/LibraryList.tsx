import type { ReactNode } from "react";
import { Library, Trash2 } from "lucide-react";
import { Badge, EmptyState } from "@mantine/core";
import { TitleRow } from "../../components/TitleRow";
import {
  ErrorBanner,
  IconButton,
  ListSection,
  Skeleton,
} from "../../components/ui";
import { confirmAction } from "../../components/confirm";
import { t } from "../../i18n";
import type { ExamDocument, ExamLibrary } from "../../generated/persistence";
import {
  Row,
  Rows,
  Workspace,
  documentOccasion,
  roleName,
  subjectLabel,
  teacherLine,
  type ViewProps,
} from "./ExamList";
import { refreshLibrary, showLibrary } from "./exam-queries";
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
      <IconButton
        label={label}
        className={styles.rowTool}
        onClick={async () => {
          if (!(await confirmAction(label, t("common.delete")))) return;
          const answer = await call({ kind, id });
          if (answer?.kind === "library") {
            closeReader(id);
            void showLibrary(answer.value);
          }
        }}
      >
        <Trash2 size={16} aria-hidden />
      </IconButton>
    );
  };
  const section = (
    key: "saved" | "downloaded" | "submitted",
    items: ExamDocument[],
    removal?: "removeDownload" | "deleteSubmission",
  ) =>
    items.length > 0 && (
      <ListSection key={key} heading={t(`examShare.${key}`)}>
        <Rows>
          {items.map((document) => (
            <DocumentRow
              key={document.id}
              document={document}
              open={open}
              opening={opening}
              current={reading === document.id}
              tool={removal && remove(removal, document.id)}
            />
          ))}
        </Rows>
      </ListSection>
    );

  const empty =
    library &&
    !library.saved.length &&
    !library.downloaded.length &&
    !library.submitted.length;
  return (
    <Workspace
      label={t("examShare.library")}
      list={
        failed && !library ? (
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
        )
      }
      detail={
        pane || (
          <>
            <TitleRow />
            <EmptyState
              icon={<Library />}
              description={t("examShare.pickDocument")}
            />
          </>
        )
      }
    />
  );
}

function DocumentRow({
  document,
  open,
  opening,
  current,
  tool,
}: {
  document: ExamDocument;
  open: (id: string) => void;
  opening?: string;
  current?: boolean;
  tool?: ReactNode;
}) {
  return (
    <Row
      title={document.subjects.map(subjectLabel).join(" / ")}
      tag={
        document.role && (
          <Badge color={document.role === "answer" ? "ok" : "muted"}>
            {roleName(document.role, document.roleText)}
          </Badge>
        )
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
      tool={tool}
    />
  );
}
