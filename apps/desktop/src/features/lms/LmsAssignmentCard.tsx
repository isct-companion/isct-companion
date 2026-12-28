import { DueChip } from "../assignments/DueChip";
import { Button, Badge, UnstyledButton } from "@mantine/core";
import { formatJst } from "../../lib/civil-date";
import { type OpenedContent } from "./reading-state";
import { RichContent, type LinkedFolders } from "./RichContent";
import type { Assignment } from "../../lib/model";
import { t } from "../../i18n";
import { AssignmentWorkspaceFooter } from "./AssignmentWorkspaceCard";
import { LmsIcon } from "./LmsIcon";
import { type AssignmentDetail } from "../../api/core-query";
import styles from "./lms.module.scss";
import clsx from "clsx";

/** Assignment card: state and deadline first, the teacher's text on request. */
export function LmsAssignmentCard({
  assignment: a,
  detail,
  assignmentState,
  availability,
  deadline,
  original,
  showBody,
  query,
  toggleDetails,
  locale,
  open,
  openLink,
  linkedFolders,
  workspaces,
}: {
  assignment: Assignment;
  detail?: AssignmentDetail;
  assignmentState?: AssignmentDetail["state"];
  availability?: AssignmentDetail["handInAvailability"];
  deadline?: AssignmentDetail["deadline"];
  original: boolean;
  showBody: boolean;
  query: string;
  toggleDetails: () => void;
  locale: string;
  open: (content: OpenedContent) => void;
  openLink: (url: string, title: string, anchor?: Element) => void;
  linkedFolders: LinkedFolders;
  workspaces: boolean;
}) {
  const done = assignmentState === "submitted" || assignmentState === "graded";
  const due = deadline ? new Date(deadline.at) : undefined;
  const state =
    assignmentState &&
    {
      open: "open",
      overdue: "missed",
      closed: "missed",
      submitted: "done",
      graded: "graded",
    }[assignmentState];
  const body =
    (original
      ? (detail?.originalBodyHtml ?? detail?.bodyHtml)
      : detail?.bodyHtml) ?? "";
  const hasBody = Boolean(body || a.details?.trim());
  const submit = (preparedUrl?: string) =>
    open({
      id: `official:${a.id}`,
      title: a.title,
      kind: "official",
      url: preparedUrl ?? a.sourceUrl!,
    });
  return (
    <article
      className={clsx(styles.lmsAssignmentCard, state && styles[state])}
      data-assignment={a.id}
    >
      <header>
        <div className={styles.lmsAssignmentTitle}>
          <h4>
            {hasBody && !query.trim() ? (
              <UnstyledButton
                className={styles.lmsAssignmentToggle}
                aria-expanded={showBody}
                onClick={toggleDetails}
              >
                {a.title}
                <LmsIcon
                  name="chevron"
                  size={12}
                  className={styles.lmsAssignmentChevron}
                />
              </UnstyledButton>
            ) : (
              a.title
            )}
          </h4>
          {due && (
            <time dateTime={deadline?.at}>
              {t("lms.due")}{" "}
              {formatJst(due, locale, {
                date: true,
                weekday: "short",
                time: true,
              })}
            </time>
          )}
        </div>
        {deadline && !done ? (
          <DueChip due={deadline} locale={locale} />
        ) : (
          state && (
            <Badge
              color={
                state === "graded" || state === "done"
                  ? "ok"
                  : state === "missed"
                    ? "danger"
                    : "muted"
              }
              className={clsx(styles.lmsAssignmentState, styles[state])}
            >
              {t(
                state === "graded"
                  ? "common.graded"
                  : state === "done"
                    ? "common.submitted"
                    : state === "missed"
                      ? "lms.notSubmitted"
                      : "common.noDeadline",
              )}
              {state === "graded" && a.grade && (
                <span className={styles.lmsAssignmentGrade}>{a.grade}</span>
              )}
            </Badge>
          )
        )}
      </header>
      {showBody && hasBody && (
        <div className={styles.lmsAssignmentBody}>
          {body ? (
            <RichContent
              html={body}
              courseId={a.courseId}
              openLink={openLink}
              folders={linkedFolders}
            />
          ) : (
            <p>{a.details}</p>
          )}
        </div>
      )}
      {workspaces ? (
        <AssignmentWorkspaceFooter
          assignment={a}
          state={assignmentState}
          availability={availability}
          dueAt={deadline?.at}
          submit={
            a.sourceUrl && availability !== "unavailable" ? submit : undefined
          }
        />
      ) : (
        <footer>
          {a.sourceUrl && availability !== "unavailable" && (
            <Button
              variant={done ? "subtle" : "filled"}
              rightSection={<LmsIcon name="external" size={13} />}
              onClick={() => submit()}
            >
              {t(done ? "lms.viewInLMS" : "common.submitInLMS")}
            </Button>
          )}
        </footer>
      )}
    </article>
  );
}
