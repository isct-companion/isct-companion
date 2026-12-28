import { useState } from "react";
import { FileText } from "lucide-react";
import { Box, Button, Group, Stack, Text } from "@mantine/core";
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
  Rows,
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
const quiet = (line: string) => (
  <Text size="sm" c="muted" px="space5" py="space4">
    {line}
  </Text>
);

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
      <Rows>
        {state.subjects.map((subject) => (
          <Row
            key={subject.code}
            title={subjectLabel(subject)}
            meta={subject.code}
            onClick={() => choose(subject.code)}
          />
        ))}
      </Rows>
    ) : (
      quiet(t("examShare.noSubjects"))
    );
  const page = state?.page;
  if (!page) return <Skeleton count={3} />;
  const sets = page.sets;
  // Core knows the person's class only when the subject came from a course.
  const grouped = page.classId !== null;
  const mine = sets.filter((set) => !grouped || set.mine);
  const others = grouped ? sets.filter((set) => !set.mine) : [];
  const rows = (list: ExamSet[]) => (
    <Stack component="ul" gap={0} className={styles.sets}>
      {list.map((set) => (
        <SetRow
          key={set.documents[0]?.id}
          set={set}
          open={open}
          opening={opening}
          reading={reading}
        />
      ))}
    </Stack>
  );
  return (
    <>
      {!sets.length ? (
        quiet(t("examShare.noDocuments"))
      ) : (
        <>
          {mine.length > 0
            ? rows(mine)
            : grouped && quiet(t("examShare.noOwnTeacher"))}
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
      <Group gap="space1" pt="space2" pb="space5">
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
    // The sitting keeps at least 12rem; when its documents do not fit beside
    // it they move to their own row instead of squeezing the title (CJK text
    // can break between any two glyphs).
    <Group
      component="li"
      gap="space2"
      className={styles.set}
      aria-current={current || undefined}
    >
      <Group gap="space4" wrap="nowrap" flex="1 1 12rem" miw={0}>
        <FileText size={16} color="var(--accent)" aria-hidden />
        <Text>{set.academicYear ?? "—"}</Text>
        <Box miw={0}>
          <Text fw={600}>
            {occasionLabel(set, set.documents[0]?.fileName ?? "")}
          </Text>
          {set.showTeachers && (
            <Text size="xs" c="muted" truncate>
              {teacherLine(set)}
            </Text>
          )}
        </Box>
      </Group>
      <Group gap="space2" justify="flex-end" ml="auto">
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
      </Group>
    </Group>
  );
}
