import { useSettings } from "../../stores/settings";
import { DueChip } from "../assignments/DueChip";
import {
  Badge,
  Box,
  Button,
  Group,
  Text,
  Title,
  UnstyledButton,
} from "@mantine/core";
import { formatJst } from "../../lib/civil-date";
import { type OpenedContent } from "./reading-state";
import { RichContent, type LinkedFolders } from "./RichContent";
import type { Assignment } from "../../lib/model";
import { t } from "../../i18n";
import { assignmentRowStatus } from "../../lib/academic";
import { markAssignment } from "../assignments/marks";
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
  open: (content: OpenedContent) => void;
  openLink: (url: string, title: string, anchor?: Element) => void;
  linkedFolders: LinkedFolders;
  workspaces: boolean;
}) {
  const { locale } = useSettings();
  const { finished, doneOffered } = assignmentRowStatus(assignmentState);
  const marked = assignmentState === "done";
  const due = deadline ? new Date(deadline.at) : undefined;
  const state =
    assignmentState &&
    {
      open: "open",
      overdue: "missed",
      closed: "missed",
      done: "done",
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
      {/* The chip goes below the title before it squeezes it to a sliver. */}
      <Group
        component="header"
        gap="space2"
        justify="space-between"
        align="flex-start"
      >
        <Box flex="1 1 220px" miw={0}>
          <Title order={4} size="h3">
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
          </Title>
          {due && (
            <Text
              component="time"
              display="block"
              size="sm"
              c="muted"
              dateTime={deadline?.at}
            >
              {t("lms.due")}{" "}
              {formatJst(due, locale, {
                date: true,
                weekday: "short",
                time: true,
              })}
            </Text>
          )}
        </Box>
        {deadline && !finished ? (
          <DueChip due={deadline} />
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
            >
              {t(
                state === "graded"
                  ? "common.graded"
                  : marked
                    ? "common.done"
                    : state === "done"
                      ? "common.submitted"
                      : state === "missed"
                        ? "lms.notSubmitted"
                        : "common.noDeadline",
              )}
              {state === "graded" && a.grade && ` ${a.grade}`}
            </Badge>
          )
        )}
      </Group>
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
          mark={
            // Work handed in on paper never shows as submitted on the LMS.
            doneOffered && (
              <Button
                variant="subtle"
                onClick={() => markAssignment(a, "done", !marked)}
              >
                {t(marked ? "common.markNotDone" : "common.markDone")}
              </Button>
            )
          }
          submit={
            a.sourceUrl && availability !== "unavailable" ? submit : undefined
          }
        />
      ) : (
        <Group component="footer" gap="space8" mt="space4">
          {a.sourceUrl && availability !== "unavailable" && (
            <Button
              variant={finished ? "subtle" : "filled"}
              rightSection={<LmsIcon name="external" size={14} />}
              onClick={() => submit()}
            >
              {t(finished ? "lms.viewInLMS" : "common.submitInLMS")}
            </Button>
          )}
        </Group>
      )}
    </article>
  );
}
