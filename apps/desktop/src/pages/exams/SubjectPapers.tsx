import { useState } from "react";
import { FileText } from "lucide-react";
import { Button, Group } from "@mantine/core";
import { ErrorBanner, FoldToggle, Skeleton } from "../../components/ui";
import { notify } from "../../stores/notifications";
import { t } from "../../i18n";
import type {
  ExamChoices,
  ExamDocument,
  ExamSet,
} from "../../generated/persistence";
import { RequestDialog } from "./ExamDialogs";
import {
  Row,
  loadChoices,
  occasionLabel,
  roleName,
  subjectLabel,
  teacherLine,
  type Call,
  type OpenUpload,
} from "./ExamList";
import type { SubjectPapersState } from "./exam-queries";
import styles from "./exams-page.module.scss";

/** A document's role on its pill, with the number Core gives it when its
 * sitting holds several of that role. */
const roleLabel = (document: ExamDocument) =>
  [
    roleName(document.role, document.roleText) ?? t("examShare.file"),
    document.number,
  ]
    .filter(Boolean)
    .join(" ");
/** A subject's sittings inside its panel: the person's own class's
 * teachers first, the rest behind one toggle, then a way to share or ask for
 * what is missing. */
export function SubjectPapers({
  state,
  call,
  open,
  opening,
  reading,
  retry,
  choose,
  openUpload,
}: {
  state?: SubjectPapersState;
  call: Call;
  open: (id: string) => void;
  opening?: string;
  reading?: string;
  retry: () => void;
  choose: (code: string) => void;
  openUpload: OpenUpload;
}) {
  /** The request form's choices while it is open. */
  const [requesting, setRequesting] = useState<ExamChoices>();
  const [othersOpen, setOthersOpen] = useState(false);
  if (state?.failed)
    return (
      <ErrorBanner onRetry={retry}>{t("examShare.loadFailed")}</ErrorBanner>
    );
  if (state?.subjects)
    return state.subjects.length ? (
      <ul className={styles.examList}>
        {state.subjects.map((subject) => (
          <Row
            key={subject.code}
            title={subjectLabel(subject)}
            meta={subject.code}
            onClick={() => choose(subject.code)}
          />
        ))}
      </ul>
    ) : (
      <p className={styles.examQuiet}>{t("examShare.noSubjects")}</p>
    );
  const page = state?.page;
  if (!page) return <Skeleton count={3} />;
  const sets = page.sets;
  // Core knows the person's class only when the subject came from a course.
  const grouped = page.classId !== null;
  const mine = sets.filter((set) => !grouped || set.mine);
  const others = grouped ? sets.filter((set) => !set.mine) : [];
  const rows = (list: ExamSet[]) => (
    <ul className={styles.examSets}>
      {list.map((set) => (
        <SetRow
          key={set.documents[0]?.id}
          set={set}
          open={open}
          opening={opening}
          reading={reading}
        />
      ))}
    </ul>
  );
  return (
    <>
      {!sets.length ? (
        <p className={styles.examQuiet}>{t("examShare.noDocuments")}</p>
      ) : (
        <>
          {mine.length > 0
            ? rows(mine)
            : grouped && (
                <p className={styles.examQuiet}>
                  {t("examShare.noOwnTeacher")}
                </p>
              )}
          {others.length > 0 && (
            <>
              <FoldToggle
                open={othersOpen}
                onToggle={() => setOthersOpen(!othersOpen)}
              >
                {t("examShare.otherTeachers", { count: others.length })}
              </FoldToggle>
              {othersOpen && rows(others)}
            </>
          )}
        </>
      )}
      <Group gap="space1" align="stretch" className={styles.examPanelActions}>
        <Button
          variant="subtle"
          size="compact-sm"
          onClick={() =>
            openUpload({ kind: "subject", code: page.subject.code })
          }
        >
          {t("examShare.uploadHere")}
        </Button>
        <Button
          variant="subtle"
          size="compact-sm"
          onClick={() => void loadChoices(call).then(setRequesting)}
        >
          {t("examShare.newRequest")}
        </Button>
      </Group>
      {requesting && (
        <RequestDialog
          subject={page}
          choices={requesting}
          close={() => setRequesting(undefined)}
          submit={async (draft) => {
            if (await call({ kind: "createRequest", draft })) {
              setRequesting(undefined);
              notify.info(t("examShare.requestCreated"));
            }
          }}
        />
      )}
    </>
  );
}

/** One sitting. The sitting is a label; each of its documents (question,
 * answer, …) is its own pill button, and only the one being opened spins. */
function SetRow({
  set,
  open,
  opening,
  reading,
}: {
  set: ExamSet;
  open: (id: string) => void;
  opening?: string;
  reading?: string;
}) {
  const current = set.documents.some((d) => d.id === reading);
  return (
    <li className={styles.examSet} aria-current={current || undefined}>
      <div className={styles.examSetMain}>
        <FileText size={15} strokeWidth={1.75} aria-hidden />
        <span className={styles.examSetYear}>{set.academicYear ?? "—"}</span>
        <span className={styles.examSetText}>
          <strong>
            {occasionLabel(set, set.documents[0]?.fileName ?? "")}
          </strong>
          {set.showTeachers && <small>{teacherLine(set)}</small>}
        </span>
      </div>
      <span className={styles.examSetRoles}>
        {set.documents.map((document) => (
          <Button
            key={document.id}
            variant={document.id === reading ? "outline" : "light"}
            color={document.role === "answer" ? "ok" : "accent"}
            size="compact-sm"
            radius="xl"
            aria-pressed={document.id === reading}
            loading={document.id === opening}
            title={document.note ?? document.fileName}
            onClick={() => open(document.id)}
          >
            {roleLabel(document)}
          </Button>
        ))}
      </span>
    </li>
  );
}
