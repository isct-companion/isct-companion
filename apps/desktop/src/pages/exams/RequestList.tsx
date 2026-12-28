import { useState } from "react";
import { Inbox, Upload } from "lucide-react";
import {
  Button,
  EmptyState,
  SegmentedControl,
  Badge,
  Group,
  Stack,
  Text,
  Title,
} from "@mantine/core";
import { TitleRow } from "../../components/TitleRow";
import { ErrorBanner, Skeleton } from "../../components/ui";
import { confirmAction } from "../../components/confirm";
import { lookup, t } from "../../i18n";
import type { ExamRequest } from "../../generated/persistence";
import {
  Row,
  Rows,
  Workspace,
  occasionName,
  roleName,
  subjectLabel,
  teacherLine,
  type OpenUpload,
  type ViewProps,
} from "./ExamList";
import { useExamRequests } from "./exam-queries";
import frame from "../../components/page.module.scss";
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
    <Workspace
      label={t("examShare.requests")}
      top={
        <SegmentedControl
          value={mine ? "mine" : "open"}
          onChange={(value) => setMine(value === "mine")}
          data={[
            { value: "open", label: t("examShare.openRequests") },
            { value: "mine", label: t("examShare.myRequests") },
          ]}
        />
      }
      list={
        failed ? (
          <ErrorBanner onRetry={reload}>
            {t("examShare.loadFailed")}
          </ErrorBanner>
        ) : !items ? (
          <Skeleton count={5} />
        ) : items.length ? (
          <>
            <Rows>
              {items.map((item) => (
                <Row
                  key={item.id}
                  title={subjectLabel(item.subject)}
                  tag={
                    item.status !== "open" && (
                      <Badge
                        color={item.status === "fulfilled" ? "ok" : "muted"}
                      >
                        {lookup(`examShare.requestStatus.${item.status}`) ??
                          item.status}
                      </Badge>
                    )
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
            </Rows>
            {more && (
              <Group justify="center" py="space4">
                <Button variant="subtle" loading={loadingMore} onClick={more}>
                  {t("examShare.more")}
                </Button>
              </Group>
            )}
          </>
        ) : (
          <EmptyState
            size="sm"
            description={t(
              mine ? "examShare.noMyRequests" : "examShare.noOpenRequests",
            )}
          />
        )
      }
      detail={
        pane || (
          <>
            <TitleRow />
            {chosen ? (
              <div className={frame.pageBody}>
                <RequestDetail
                  item={chosen}
                  opening={opening === chosen.answerExamId}
                  reading={
                    !!chosen.answerExamId && reading === chosen.answerExamId
                  }
                  view={() => chosen.answerExamId && open(chosen.answerExamId)}
                  answer={() =>
                    openUpload({ kind: "request", request: chosen })
                  }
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
              </div>
            ) : (
              <EmptyState
                icon={<Inbox />}
                description={t("examShare.pickRequest")}
              />
            )}
          </>
        )
      }
    />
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
    <Stack component="article" gap="space5" maw={640} px="space11" pb="space10">
      <Stack component="header" gap="space2" align="flex-start">
        <Text size="sm" c="muted">
          {item.subject.code}
        </Text>
        <Title order={2} size="h1">
          {subjectLabel(item.subject)}
        </Title>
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
      </Stack>
      {facts && <Text c="muted">{facts}</Text>}
      {item.teachers.length > 0 && (
        <Text c="muted">
          {teacherLine({ teachers: item.teachers, allTeachers: false })}
        </Text>
      )}
      {item.description && (
        <Text className={styles.requestText}>{item.description}</Text>
      )}
      <Group gap="space4" mt="space4">
        {item.answerExamId && (
          <Button onClick={view} loading={opening} disabled={reading}>
            {t("examShare.viewAnswer")}
          </Button>
        )}
        {!item.mine && item.status === "open" && (
          <Button
            onClick={answer}
            leftSection={<Upload size={14} aria-hidden />}
          >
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
    </Stack>
  );
}
