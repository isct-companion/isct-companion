import { useState } from "react";
import { ChevronRight, FileText, LoaderCircle } from "lucide-react";
import { Button, ErrorBanner, Skeleton } from "../../components/ui";
import { notify } from "../../components/notifications/notify";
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
import type { SubjectPapersState } from "./useSubjectPapers";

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
      <ul className="examList">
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
      <p className="examQuiet">{t("examShare.noSubjects")}</p>
    );
  const page = state?.page;
  if (!page) return <Skeleton count={3} />;
  const sets = page.sets;
  // Core knows the person's class only when the subject came from a course.
  const grouped = page.classId !== null;
  const mine = sets.filter((set) => !grouped || set.mine);
  const others = grouped ? sets.filter((set) => !set.mine) : [];
  const rows = (list: ExamSet[]) => (
    <ul className="examSets">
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
        <p className="examQuiet">{t("examShare.noDocuments")}</p>
      ) : (
        <>
          {mine.length > 0
            ? rows(mine)
            : grouped && (
                <p className="examQuiet">{t("examShare.noOwnTeacher")}</p>
              )}
          {others.length > 0 && (
            <>
              <button
                type="button"
                className="examOthers"
                aria-expanded={othersOpen}
                onClick={() => setOthersOpen(!othersOpen)}
              >
                <ChevronRight size={14} strokeWidth={1.75} aria-hidden />
                {t("examShare.otherTeachers", { count: others.length })}
              </button>
              {othersOpen && rows(others)}
            </>
          )}
        </>
      )}
      <div className="examPanelActions">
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
      </div>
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
    <li className="examSet" aria-current={current || undefined}>
      <div className="examSetMain">
        <FileText size={15} strokeWidth={1.75} aria-hidden />
        <span className="examSetYear">{set.academicYear ?? "—"}</span>
        <span className="examSetText">
          <strong>
            {occasionLabel(set, set.documents[0]?.fileName ?? "")}
          </strong>
          {set.showTeachers && <small>{teacherLine(set)}</small>}
        </span>
      </div>
      <span className="examSetRoles">
        {set.documents.map((document) => (
          <button
            key={document.id}
            type="button"
            className="examRole"
            data-role={document.role ?? undefined}
            aria-pressed={document.id === reading}
            aria-busy={document.id === opening || undefined}
            title={document.note ?? document.fileName}
            onClick={() => open(document.id)}
          >
            {document.id === opening && (
              <LoaderCircle
                size={12}
                strokeWidth={2}
                className="examSpin"
                aria-hidden
              />
            )}
            {roleLabel(document)}
          </button>
        ))}
      </span>
    </li>
  );
}
