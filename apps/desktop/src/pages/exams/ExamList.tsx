import { createContext, useContext, type ReactNode } from "react";
import { ResizableWorkspace } from "../../components/ResizableWorkspace";
import { lookup, t } from "../../i18n";
import type {
  ExamAction,
  ExamAnswer,
  ExamDocument,
  ExamSet,
  ExamSubject,
  ExamTeacher,
  ExamUploadStart,
} from "../../generated/persistence";
import { Box, Group, NavLink, Stack } from "@mantine/core";
import { ScrollColumn } from "../../components/ScrollColumn";
import styles from "./exams-page.module.scss";

/** `quiet` keeps a failure from the toast: the caller shows it in place. */
export type Call = (
  action: ExamAction,
  options?: { quiet?: boolean },
) => Promise<ExamAnswer | undefined>;
export type OpenUpload = (start: ExamUploadStart) => void;
/** The choices a form offers, asked for each time one opens: Core reads
 * them from the service and keeps them for five minutes. A failure reaches
 * the toast like every call, and the next opening asks again. */
export const loadChoices = async (call: Call) => {
  const answer = await call({ kind: "choices" });
  return answer?.kind === "choices" ? answer.value : undefined;
};
/** Core names subjects in the person's language. */
export const subjectLabel = (subject: ExamSubject) => subject.name;
/** An occasion's name: the one given for an `other` occasion, else the
 * code's label; a code this build does not know reads as "other". */
export const occasionName = (occasion: string | null, text = "") =>
  text ||
  (occasion === null
    ? undefined
    : (lookup(`examShare.occasion.${occasion}`) ??
      t("examShare.occasion.other")));
/** A role's name, as `occasionName` for occasions. */
export const roleName = (role: string | null, text = "") =>
  text ||
  (role === null
    ? undefined
    : (lookup(`examShare.role.${role}`) ?? t("examShare.role.other")));
/** Who a sitting or document is from: every teacher, the names, or none
 * known. */
export const teacherLine = (item: {
  teachers: ExamTeacher[];
  allTeachers: boolean;
}) =>
  item.allTeachers
    ? t("examShare.allTeachers")
    : item.teachers.map(({ name }) => name).join(" / ") ||
      t("examShare.unknownTeacher");
/** A sitting's or document's occasion: "Quiz 3 B", else the file name. A
 * number only follows an occasion's name. */
export const occasionLabel = (
  item: Pick<
    ExamSet,
    "occasion" | "occasionText" | "occasionNumber" | "variant"
  >,
  fallback: string,
) => {
  const name = occasionName(item.occasion, item.occasionText);
  return (
    [
      name && item.occasionNumber > 0 ? `${name} ${item.occasionNumber}` : name,
      item.variant,
    ]
      .filter(Boolean)
      .join(" ") || fallback
  );
};
export const documentOccasion = (document: ExamDocument) =>
  occasionLabel(document, document.fileName);

/** What every list takes from the page. */
export type ViewProps = {
  call: Call;
  open: (id: string) => void;
  opening?: string;
  reading?: string;
  pane: ReactNode;
};

/** What the page puts around the list column: its title row at the top, the
 * account and the partner's site at the foot. */
export const ExamChrome = createContext<{
  head: ReactNode;
  foot: ReactNode;
} | null>(null);

/** The list on the left and what it opens on the right; one layout for all
 * lists. Each column runs up to the window's top row: the list's with
 * the page title, the reader's with its own tools (ReaderPane). */
export function Workspace({
  label,
  top,
  list,
  detail,
}: {
  label: string;
  /** The quarter, the search: stays put over the scrolling list. */
  top?: ReactNode;
  list: ReactNode;
  /** Brings its own title row. */
  detail: ReactNode;
}) {
  const chrome = useContext(ExamChrome);
  return (
    <ResizableWorkspace
      id="exams"
      enabled
      firstSize={320}
      firstMin={260}
      firstMax="45%"
      secondMin="40%"
    >
      <Stack variant="column" gap={0}>
        {chrome?.head}
        <ScrollColumn
          component="nav"
          aria-label={label}
          head={
            top && (
              <Box px="space5" pt="space5">
                {top}
              </Box>
            )
          }
        >
          <Box p="space5">{list}</Box>
        </ScrollColumn>
        {chrome?.foot}
      </Stack>
      <Stack variant="column" gap={0} className={styles.detail}>
        {detail}
      </Stack>
    </ResizableWorkspace>
  );
}

/** Rows of one list. */
export const Rows = ({ children }: { children: ReactNode }) => (
  <Stack component="ul" gap={0}>
    {children}
  </Stack>
);

/** One list row: a title, a muted line under it, a tag at its end, and a
 * tool of its own beside it (`rowTool`). */
export function Row({
  title,
  meta,
  tag,
  current,
  pending,
  disabled,
  onClick,
  tool,
}: {
  title: ReactNode;
  meta?: ReactNode;
  tag?: ReactNode;
  current?: boolean;
  pending?: boolean;
  disabled?: boolean;
  onClick: () => void;
  tool?: ReactNode;
}) {
  return (
    <Group component="li" gap="space2" wrap="nowrap" className={styles.row}>
      <NavLink
        component="button"
        type="button"
        flex={1}
        miw={0}
        label={title}
        description={meta}
        rightSection={tag}
        active={current}
        aria-current={current || undefined}
        aria-busy={pending || undefined}
        // Mantine only dims a disabled row; the keyboard would still press it.
        disabled={disabled}
        aria-disabled={disabled || undefined}
        onClick={disabled ? undefined : onClick}
      />
      {tool}
    </Group>
  );
}
