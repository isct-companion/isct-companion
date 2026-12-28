import { useState } from "react";
import { Inbox, Upload } from "lucide-react";
import {
  Button,
  EmptyState,
  SegmentedControl,
  Badge,
  Group,
} from "@mantine/core";
import { ErrorBanner, Skeleton } from "../../components/ui";
import { confirmAction } from "../../components/confirm";
import { lookup, t } from "../../i18n";
import type { ExamRequest } from "../../generated/persistence";
import {
  Row,
  Workspace,
  occasionName,
  roleName,
  subjectLabel,
  teacherLine,
  type OpenUpload,
  type ViewProps,
} from "./ExamList";
import { useExamRequests } from "./exam-queries";
import clsx from "clsx";
import styles from "./exams-page.module.scss";

const requestFacts = (item: ExamRequest) =>
  [item.academicYear, occasionName(item.occasion), roleName(item.wantedRole)]
    .filter(Boolean)
    .join(" · ");

export function RequestList({
  call,
  open,
  opening,
  reading,
  pane,
  closeReader,
  openUpload,
}: ViewProps & { closeReader: () => void; openUpload: OpenUpload }) {
  const [mine, setMine] = useState(false);
  const [selected, setSelected] = useState<string>();
  const { items, failed, reload, more, loadingMore, show } = useExamRequests(
    call,
    mine,
  );
  const chosen = items?.find((item) => item.id === selected);

  return (
    <Workspace>
      <div className={styles.examPane}>
        <SegmentedControl
          value={mine ? "mine" : "open"}
          onChange={(value) => setMine(value === "mine")}
          data={[
            { value: "open", label: t("examShare.openRequests") },
            { value: "mine", label: t("examShare.myRequests") },
          ]}
        />
        <div className={styles.scroll}>
          {failed ? (
            <ErrorBanner onRetry={reload}>
              {t("examShare.loadFailed")}
            </ErrorBanner>
          ) : !items ? (
            <Skeleton count={5} />
          ) : items.length ? (
            <>
              <ul className={styles.examList}>
                {items.map((item) => (
                  <Row
                    key={item.id}
                    title={
                      <>
                        {subjectLabel(item.subject)}
                        {item.status !== "open" && (
                          <Badge
                            color={item.status === "fulfilled" ? "ok" : "muted"}
                          >
                            {lookup(`examShare.requestStatus.${item.status}`) ??
                              item.status}
                          </Badge>
                        )}
                      </>
                    }
                    meta={
                      [requestFacts(item), item.description]
                        .filter(Boolean)
                        .join(" · ") || item.subject.code
                    }
                    current={selected === item.id}
                    onClick={() => {
                      setSelected(item.id);
                      closeReader();
                    }}
                  />
                ))}
              </ul>
              {more && (
                <Button
                  variant="subtle"
                  className={styles.examMore}
                  loading={loadingMore}
                  onClick={more}
                >
                  {t("examShare.more")}
                </Button>
              )}
            </>
          ) : (
            <EmptyState
              size="sm"
              description={t(
                mine ? "examShare.noMyRequests" : "examShare.noOpenRequests",
              )}
            />
          )}
        </div>
      </div>
      <div className={clsx(styles.examPane, styles.examDetail)}>
        {pane ||
          (chosen ? (
            <RequestDetail
              item={chosen}
              opening={opening === chosen.answerExamId}
              reading={!!chosen.answerExamId && reading === chosen.answerExamId}
              view={() => chosen.answerExamId && open(chosen.answerExamId)}
              answer={() => openUpload({ kind: "request", request: chosen })}
              setOpen={async (next) => {
                const answer = await call({
                  kind: "setRequestOpen",
                  id: chosen.id,
                  open: next,
                  mine,
                });
                if (answer?.kind === "requests") await show(answer.value);
              }}
              remove={async () => {
                if (
                  !(await confirmAction(
                    t("examShare.deleteRequest"),
                    t("common.delete"),
                  ))
                )
                  return;
                const answer = await call({
                  kind: "deleteRequest",
                  id: chosen.id,
                  mine,
                });
                if (answer?.kind === "requests") {
                  setSelected(undefined);
                  await show(answer.value);
                }
              }}
            />
          ) : (
            <EmptyState
              icon={<Inbox />}
              description={t("examShare.pickRequest")}
            />
          ))}
      </div>
    </Workspace>
  );
}

/** One request in full: what is wanted and from whom, what it is for, and
 * what to do next: share a file, see the shared one, or manage one's own. */
function RequestDetail({
  item,
  opening,
  reading,
  view,
  answer,
  setOpen,
  remove,
}: {
  item: ExamRequest;
  opening: boolean;
  reading: boolean;
  view: () => void;
  answer: () => void;
  setOpen: (open: boolean) => Promise<void>;
  remove: () => Promise<void>;
}) {
  const facts = requestFacts(item);
  return (
    <article className={styles.examRequest}>
      <header>
        <small>{item.subject.code}</small>
        <h2>{subjectLabel(item.subject)}</h2>
        <Badge
          color={
            item.status === "fulfilled"
              ? "ok"
              : item.status === "open"
                ? "accent"
                : "muted"
          }
        >
          {lookup(`examShare.requestStatus.${item.status}`) ?? item.status}
        </Badge>
      </header>
      {facts && <p className={styles.examRequestFacts}>{facts}</p>}
      {item.teachers.length > 0 && (
        <p className={styles.examRequestFacts}>
          {teacherLine({ teachers: item.teachers, allTeachers: false })}
        </p>
      )}
      {item.description && (
        <p className={styles.examRequestText}>{item.description}</p>
      )}
      <Group gap="space4" align="stretch" mt="space4">
        {item.answerExamId && (
          <Button onClick={view} loading={opening} disabled={reading}>
            {t("examShare.viewAnswer")}
          </Button>
        )}
        {!item.mine && item.status === "open" && (
          <Button onClick={answer}>
            <Upload size={15} strokeWidth={1.75} aria-hidden />
            {t("examShare.upload.answerRequest")}
          </Button>
        )}
        {item.mine && (
          <>
            <Button
              variant="light"
              onClick={() => void setOpen(item.status !== "open")}
            >
              {t(
                item.status === "open"
                  ? "examShare.closeRequest"
                  : "examShare.reopenRequest",
              )}
            </Button>
            <Button
              variant="subtle"
              color="danger"
              onClick={() => void remove()}
            >
              {t("common.delete")}
            </Button>
          </>
        )}
      </Group>
    </article>
  );
}
