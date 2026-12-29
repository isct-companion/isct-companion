import { ChevronLeft, ChevronRight, Search, X } from "lucide-react";
import { useEffect, useState } from "react";
import { desktopBridge } from "../../api/desktop-bridge";
import { errorText } from "../../lib/error-text";
import {
  ActionIcon,
  Button,
  Checkbox,
  Chip,
  CloseButton,
  Group,
  Input,
  Pill,
  Progress,
  Radio,
  SegmentedControl,
  Select,
  SimpleGrid,
  Stack,
  Text,
  Textarea,
  TextInput,
  Tooltip,
} from "@mantine/core";
import { useForm } from "@mantine/form";
import { useListState } from "@mantine/hooks";
import {
  FormActions,
  IconButton,
  Modal,
  Notice,
  RemovablePill,
} from "../../components/ui";
import { lookup, t, type MessageKey } from "../../i18n";
import type {
  ExamAction,
  ExamAnswer,
  ExamChoices,
  ExamOccasion,
  ExamReportReason,
  ExamRequestDraft,
  ExamRole,
  ExamSubject,
  ExamSubjectPage,
  ExamUploadDraft,
  ExamUploadEdit,
  ExamUploadFile,
  ExamUploadForm,
  ExamUploadReadiness,
  ExamUploadStatus,
} from "../../generated/persistence";
import { Row, Rows } from "./ExamList";
import styles from "./exams-page.module.scss";

/** The academic years the service names, newest first; none when it names
 * no range. */
const years = ({ limits: { earliestYear, latestYear } }: ExamChoices) =>
  earliestYear === null || latestYear === null
    ? []
    : Array.from({ length: latestYear - earliestYear + 1 }, (_, i) =>
        String(latestYear - i),
      );
/** A limit as a field's hint; a limit the service does not send is none. */
const hint = (limit: number | null) => limit ?? undefined;

/** Asks for documents of one subject; every field but the subject is optional. */
export function RequestDialog({
  subject,
  choices,
  close,
  submit,
}: {
  subject: ExamSubjectPage;
  choices: ExamChoices;
  close: () => void;
  submit: (draft: ExamRequestDraft) => Promise<void>;
}) {
  // "" and "any" stand for no choice.
  const form = useForm({
    initialValues: {
      classId: "",
      year: "",
      occasion: "",
      role: "any",
      description: "",
    },
  });
  const classes = subject.rows.flatMap((row) =>
    row.classIds.slice(0, 1).map((id) => ({
      value: String(id),
      label:
        [...row.labels, ...row.teachers.map(({ name }) => name), row.taughtIn]
          .filter(Boolean)
          .join(" · ") || String(id),
    })),
  );
  return (
    <Modal opened onClose={close} title={t("examShare.newRequest")}>
      <form
        onSubmit={form.onSubmit((values) =>
          submit({
            subjectCode: subject.subject.code,
            classId: Number(values.classId) || null,
            academicYear: Number(values.year) || null,
            occasion: (values.occasion || null) as ExamOccasion | null,
            wantedRole:
              values.role === "any" ? null : (values.role as ExamRole),
            description: values.description.trim(),
          }),
        )}
      >
        <Stack>
          {classes.length > 1 && (
            <Select
              label={t("examShare.class")}
              {...form.getInputProps("classId")}
              data={[
                { value: "", label: t("examShare.allClasses") },
                ...classes,
              ]}
            />
          )}
          <SimpleGrid cols={2} spacing="space6">
            <Select
              label={t("examShare.year")}
              {...form.getInputProps("year")}
              data={[
                { value: "", label: t("examShare.allYears") },
                ...years(choices),
              ]}
            />
            <Select
              label={t("examShare.occasion")}
              {...form.getInputProps("occasion")}
              data={[
                { value: "", label: t("examShare.allOccasions") },
                ...choices.requestOccasions.map((value) => ({
                  value,
                  label: t(`examShare.occasion.${value}`),
                })),
              ]}
            />
          </SimpleGrid>
          <Input.Wrapper label={t("examShare.fileType")}>
            <SegmentedControl
              {...form.getInputProps("role")}
              data={[
                { value: "any", label: t("examShare.anyRole") },
                ...choices.requestRoles.map((value) => ({
                  value,
                  label: t(`examShare.role.${value}`),
                })),
              ]}
            />
          </Input.Wrapper>
          <Textarea
            label={t("examShare.description")}
            rows={3}
            maxLength={hint(choices.limits.requestDescription)}
            {...form.getInputProps("description")}
          />
          <FormActions
            onCancel={close}
            submit={t("examShare.sendRequest")}
            submitProps={{ loading: form.submitting }}
          />
        </Stack>
      </form>
    </Modal>
  );
}

export function ReportDialog({
  choices,
  close,
  submit,
}: {
  choices: ExamChoices;
  close: () => void;
  submit: (reason: ExamReportReason, detail: string) => Promise<void>;
}) {
  const form = useForm({
    initialValues: { reason: choices.reportReasons.at(0), detail: "" },
  });
  return (
    <Modal opened onClose={close} title={t("examShare.report")}>
      <form
        onSubmit={form.onSubmit(({ reason, detail }) =>
          reason ? submit(reason, detail.trim()) : undefined,
        )}
      >
        <Stack>
          <Radio.Group
            label={t("examShare.reportReason")}
            {...form.getInputProps("reason")}
            value={form.values.reason ?? ""}
          >
            <Stack gap="space5">
              {choices.reportReasons.map((value) => (
                <Radio
                  key={value}
                  value={value}
                  label={t(`examShare.reason.${value}`)}
                />
              ))}
            </Stack>
          </Radio.Group>
          <Textarea
            label={t("examShare.description")}
            rows={3}
            maxLength={hint(choices.limits.reportDetail)}
            {...form.getInputProps("detail")}
          />
          <FormActions
            onCancel={close}
            submit={t("examShare.sendReport")}
            submitProps={{ color: "danger", loading: form.submitting }}
          />
        </Stack>
      </form>
    </Modal>
  );
}

/** Shares a past exam. Core owns the form: it starts it from a subject or a
 * request, applies the edits that follow a rule (subjects, role), checks the
 * files and merges photos into one PDF; this dialog keeps the choices. */
export function UploadDialog({
  form: initial,
  choices,
  running,
  status,
  run,
  submit,
  close,
  cancel,
}: {
  form: ExamUploadForm;
  choices: ExamChoices;
  running: boolean;
  status: ExamUploadStatus;
  run: (action: ExamAction) => Promise<ExamAnswer | undefined>;
  submit: (action: ExamAction) => Promise<void>;
  close: () => void;
  cancel: () => void;
}) {
  // Apart from the form, which copies its values on every change: Core is
  // asked about the files only when this list itself changes.
  const [files, fileList] = useListState<ExamUploadFile>();
  // A Core edit answers new values; what went wrong with the files stays.
  const form = useForm({
    initialValues: initial,
    clearInputErrorOnChange: false,
  });
  const [query, setQuery] = useState("");
  const [matches, setMatches] = useState<ExamSubject[]>();
  const [choosing, setChoosing] = useState(false);
  const [finding, setFinding] = useState(false);
  const { draft, subjects, teachers } = form.values;
  const { limits } = choices;
  const role = choices.roles.find((choice) => choice.role === draft.role);
  const occasions = role?.occasions ?? [];
  const answerSources = role?.answerSources ?? [];
  const pending = status.phase === "pending";
  const waiting = running || choosing || finding;
  const disabled = waiting || pending;
  const teachersDisabled = disabled || draft.allTeachers;
  const numbered =
    draft.occasion !== null && choices.numbered.includes(draft.occasion);

  // Core checks the file selection; the service checks the rest at send.
  const [checked, setChecked] = useState<{
    files: ExamUploadFile[];
    readiness: ExamUploadReadiness;
  }>();
  const readiness = checked?.files === files ? checked.readiness : undefined;
  const canSubmit = !disabled && readiness?.reasonKey === null;
  useEffect(() => {
    if (choosing) return;
    let current = true;
    void run({ kind: "uploadReadiness", files }).then((answer) => {
      if (current && answer?.kind === "uploadReadiness")
        setChecked({ files, readiness: answer.value });
    });
    return () => {
      current = false;
    };
  }, [choosing, files, run]);

  const update = (change: Partial<ExamUploadDraft>) =>
    form.setFieldValue("draft", (previous) => ({ ...previous, ...change }));

  /** Core applies the edits that follow a rule and answers the whole form. */
  const edit = async (change: ExamUploadEdit) => {
    setFinding(true);
    try {
      const answer = await run({
        kind: "editUpload",
        form: form.getValues(),
        edit: change,
      });
      if (answer?.kind === "uploadForm") form.setValues(answer.value);
      return answer?.kind === "uploadForm";
    } finally {
      setFinding(false);
    }
  };

  const chooseFiles = async () => {
    setChoosing(true);
    form.clearFieldError("files");
    try {
      const pick = desktopBridge.examUploadPickFiles;
      if (!pick) throw new Error(t("examShare.upload.failedFiles"));
      const picked = await pick(t("examShare.upload.chooseFiles"));
      // Each pick adds pages after the ones already chosen; a file picked
      // again keeps its place.
      if (picked)
        fileList.setState((previous) => [
          ...previous,
          ...picked.filter(
            (file) => !previous.some(({ path }) => path === file.path),
          ),
        ]);
    } catch (failure) {
      form.setFieldError("files", errorText(failure));
    } finally {
      setChoosing(false);
    }
  };

  const searchSubjects = async () => {
    if (disabled || !query.trim()) return;
    setFinding(true);
    try {
      const answer = await run({ kind: "search", query });
      if (answer?.kind === "subjects") {
        const selected = new Set(draft.subjectCodes);
        setMatches(answer.value.filter((match) => !selected.has(match.code)));
      }
    } finally {
      setFinding(false);
    }
  };

  return (
    <Modal
      opened
      busy={waiting}
      onClose={close}
      closeOnClickOutside={false}
      withCloseButton={!waiting}
      size="lg"
      title={
        form.values.request
          ? t("examShare.upload.answerRequest")
          : t("examShare.uploadTitle", {
              subject: subjects[0]?.subject.name ?? "",
            })
      }
    >
      <form
        onSubmit={form.onSubmit(({ draft }) => {
          if (canSubmit) void submit({ kind: "upload", files, draft });
        })}
      >
        <Stack>
          <Input.Wrapper
            label={t("examShare.uploadFiles")}
            description={t("examShare.upload.fileSelection")}
            // An empty selection is where the dialog starts, not a mistake; the
            // disabled send button says enough.
            error={
              form.errors.files ||
              (readiness?.reasonKey &&
                files.length > 0 &&
                !pending &&
                !running &&
                lookup(readiness.reasonKey))
            }
            errorProps={{ role: "status" }}
          >
            {/* Pages go into the PDF in this order. */}
            <Group
              component="ol"
              gap="space3"
              aria-label={t("examShare.upload.fileOrder")}
            >
              {files.map((file, index) => (
                <Group
                  component="li"
                  gap="space2"
                  wrap="nowrap"
                  key={file.path}
                  className={styles.uploadFile}
                >
                  {files.length > 1 && (
                    <Text component="span" inherit fw={600} c="muted">
                      {index + 1}
                    </Text>
                  )}
                  <Text component="span" inherit truncate title={file.name}>
                    {file.name}
                  </Text>
                  {files.length > 1 && (
                    <>
                      {/* The files run left to right, so earlier/later. */}
                      <IconButton
                        size="xs"
                        label={t("examShare.upload.moveEarlier")}
                        disabled={disabled || index === 0}
                        aria-label={`${t("examShare.upload.moveEarlier")} ${file.name}`}
                        onClick={() =>
                          fileList.reorder({ from: index, to: index - 1 })
                        }
                      >
                        <ChevronLeft size={12} aria-hidden />
                      </IconButton>
                      <IconButton
                        size="xs"
                        label={t("examShare.upload.moveLater")}
                        disabled={disabled || index + 1 === files.length}
                        aria-label={`${t("examShare.upload.moveLater")} ${file.name}`}
                        onClick={() =>
                          fileList.reorder({ from: index, to: index + 1 })
                        }
                      >
                        <ChevronRight size={12} aria-hidden />
                      </IconButton>
                    </>
                  )}
                  <Tooltip label={t("common.remove")}>
                    <CloseButton
                      size="xs"
                      disabled={disabled}
                      aria-label={`${t("common.remove")} ${file.name}`}
                      onClick={() => fileList.remove(index)}
                    />
                  </Tooltip>
                </Group>
              ))}
              <li>
                <Button
                  variant="light"
                  size="compact-sm"
                  loading={choosing}
                  disabled={disabled}
                  onClick={() => void chooseFiles()}
                >
                  {t("examShare.upload.chooseFiles")}
                </Button>
              </li>
            </Group>
          </Input.Wrapper>
          <Input.Wrapper label={t("examShare.upload.subjects")}>
            <Group gap="space3">
              {subjects.map(({ subject, removable }) =>
                removable ? (
                  <RemovablePill
                    key={subject.code}
                    title={subject.code}
                    disabled={disabled}
                    removeLabel={`${t("common.remove")} ${subject.name}`}
                    onRemove={() =>
                      void edit({ kind: "removeSubject", code: subject.code })
                    }
                  >
                    {subject.name} <small>{subject.code}</small>
                  </RemovablePill>
                ) : (
                  <Pill key={subject.code} title={subject.code}>
                    {subject.name} <small>{subject.code}</small>
                  </Pill>
                ),
              )}
            </Group>
            {(limits.subjects === null ||
              subjects.length < limits.subjects) && (
              <TextInput
                type="search"
                mt="space3"
                maxLength={hint(limits.searchQuery)}
                value={query}
                disabled={disabled}
                aria-label={t("examShare.upload.addSubject")}
                placeholder={t("examShare.upload.addSubject")}
                onChange={(event) => {
                  setQuery(event.currentTarget.value);
                  setMatches(undefined);
                }}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.preventDefault();
                    void searchSubjects();
                  }
                }}
                rightSection={
                  <ActionIcon
                    size="sm"
                    color="accent"
                    disabled={disabled || !query.trim()}
                    aria-label={t("examShare.search")}
                    onClick={() => void searchSubjects()}
                  >
                    <Search size={14} aria-hidden />
                  </ActionIcon>
                }
              />
            )}
            {matches &&
              (matches.length ? (
                <Rows>
                  {matches.map((match) => (
                    <Row
                      key={match.code}
                      title={match.name}
                      meta={match.code}
                      disabled={disabled}
                      onClick={async () => {
                        if (
                          await edit({ kind: "addSubject", code: match.code })
                        ) {
                          setMatches(undefined);
                          setQuery("");
                        }
                      }}
                    />
                  ))}
                </Rows>
              ) : (
                <Text size="sm" c="muted" mt="space3">
                  {t("examShare.noSubjects")}
                </Text>
              ))}
          </Input.Wrapper>
          <Select
            label={t("examShare.upload.role")}
            value={draft.role}
            disabled={disabled}
            onChange={(value) =>
              void edit({ kind: "role", role: value as ExamRole })
            }
            data={choices.roles.map(({ role: value }) => ({
              value,
              label: t(`examShare.role.${value}`),
            }))}
          />
          {draft.role === "other" && (
            <TextInput
              label={t("examShare.upload.roleText")}
              maxLength={hint(limits.metadataText)}
              disabled={disabled}
              {...form.getInputProps("draft.roleText")}
            />
          )}
          <Group grow gap="space6">
            <Select
              label={t("examShare.year")}
              value={draft.academicYear ? String(draft.academicYear) : ""}
              disabled={disabled}
              onChange={(value) =>
                update({ academicYear: Number(value) || null })
              }
              data={[
                ...years(choices),
                { value: "", label: t("examShare.unknownYear") },
              ]}
            />
            {/* A role with one occasion has it set by Core. The picker
                starts again when Core clears the occasion, since a select
                with no value keeps its last pick. */}
            {occasions.length > 1 && (
              <Select
                key={draft.occasion === null ? "unpicked" : "picked"}
                label={t("examShare.occasion")}
                placeholder={t("examShare.upload.pickOccasion")}
                disabled={disabled}
                {...form.getInputProps("draft.occasion")}
                data={occasions.map((value) => ({
                  value,
                  label: t(`examShare.occasion.${value}`),
                }))}
              />
            )}
            {numbered && limits.occasionNumberMax !== null && (
              <Select
                label={t("examShare.upload.occasionNumber")}
                value={String(draft.occasionNumber)}
                disabled={disabled}
                onChange={(value) => update({ occasionNumber: Number(value) })}
                data={[
                  { value: "0", label: t("examShare.upload.noNumber") },
                  ...Array.from({ length: limits.occasionNumberMax }, (_, i) =>
                    String(i + 1),
                  ),
                ]}
              />
            )}
          </Group>
          {draft.occasion === "other" && (
            <TextInput
              label={t("examShare.upload.occasionText")}
              maxLength={hint(limits.metadataText)}
              disabled={disabled}
              {...form.getInputProps("draft.occasionText")}
            />
          )}
          <Input.Wrapper label={t("examShare.teacher")}>
            <Checkbox
              label={t("examShare.allTeachers")}
              checked={draft.allTeachers}
              disabled={disabled}
              onChange={({ currentTarget: { checked } }) =>
                update(
                  checked
                    ? { allTeachers: true, teacherIds: [], newTeachers: [] }
                    : { allTeachers: false },
                )
              }
            />
            {teachers.length > 0 && (
              <Chip.Group
                multiple
                value={draft.teacherIds}
                onChange={(ids) => {
                  if (limits.teachers === null || ids.length <= limits.teachers)
                    update({ teacherIds: ids });
                }}
              >
                <Group gap="space3" mt="space3">
                  {teachers.map((teacher) => (
                    <Chip
                      key={teacher.id}
                      value={teacher.id}
                      disabled={teachersDisabled}
                    >
                      {teacher.name}
                    </Chip>
                  ))}
                </Group>
              </Chip.Group>
            )}
            {draft.newTeachers.map((_, index) => (
              <Group key={index} mt="space3" wrap="nowrap">
                <TextInput
                  flex={1}
                  aria-label={t("examShare.upload.familyName")}
                  placeholder={t("examShare.upload.familyName")}
                  maxLength={hint(limits.metadataText)}
                  disabled={teachersDisabled}
                  {...form.getInputProps(
                    `draft.newTeachers.${index}.familyName`,
                  )}
                />
                <TextInput
                  flex={1}
                  aria-label={t("examShare.upload.givenName")}
                  placeholder={t("examShare.upload.givenName")}
                  maxLength={hint(limits.metadataText)}
                  disabled={teachersDisabled}
                  {...form.getInputProps(
                    `draft.newTeachers.${index}.givenName`,
                  )}
                />
                <IconButton
                  label={t("common.remove")}
                  disabled={teachersDisabled}
                  onClick={() =>
                    form.removeListItem("draft.newTeachers", index)
                  }
                >
                  <X size={16} aria-hidden />
                </IconButton>
              </Group>
            ))}
            <Button
              variant="subtle"
              size="compact-sm"
              mt="space2"
              disabled={
                teachersDisabled ||
                (limits.newTeachers !== null &&
                  draft.newTeachers.length >= limits.newTeachers)
              }
              onClick={() =>
                form.insertListItem("draft.newTeachers", {
                  familyName: "",
                  givenName: "",
                })
              }
            >
              {t("examShare.upload.newTeacher")}
            </Button>
          </Input.Wrapper>
          <Input.Wrapper label={t("examShare.upload.provenance")}>
            <SegmentedControl
              disabled={disabled}
              {...form.getInputProps("draft.provenance")}
              data={choices.provenances.map((value) => ({
                value,
                label: t(`examShare.upload.${value}` as MessageKey),
              }))}
            />
          </Input.Wrapper>
          {answerSources.length > 0 && (
            <Input.Wrapper label={t("examShare.upload.answerSource")}>
              <SegmentedControl
                disabled={disabled}
                {...form.getInputProps("draft.answerSource")}
                value={draft.answerSource ?? ""}
                data={answerSources.map((value) => ({
                  value,
                  label: t(`examShare.upload.${value}` as MessageKey),
                }))}
              />
            </Input.Wrapper>
          )}
          <SimpleGrid cols={2} spacing="space6">
            <TextInput
              label={t("examShare.upload.variant")}
              maxLength={hint(limits.metadataText)}
              disabled={disabled}
              {...form.getInputProps("draft.variant")}
            />
            <TextInput
              label={t("examShare.upload.note")}
              maxLength={hint(limits.note)}
              disabled={disabled}
              {...form.getInputProps("draft.note")}
            />
          </SimpleGrid>
          <Text size="sm" c="muted">
            {t("examShare.uploadPublic")}
          </Text>
          {running && <UploadProgress status={status} cancel={cancel} />}
          {pending && !running && (
            <UploadRecovery
              recover={() => void submit({ kind: "recoverUpload" })}
            />
          )}
          <FormActions
            busy={waiting}
            onCancel={close}
            submit={t("examShare.upload.title")}
            submitProps={{ loading: running, disabled: !canSubmit }}
          />
        </Stack>
      </form>
    </Modal>
  );
}

/** Where an upload is: its phase, how much is sent, and a way to stop it
 * while Core can. */
export function UploadProgress({
  status,
  cancel,
}: {
  status: ExamUploadStatus;
  cancel: () => void;
}) {
  const { phase } = status;
  const label =
    phase === "idle" || phase === "pending"
      ? t("common.loading")
      : t(`examShare.upload.${phase}`);
  return (
    <Notice
      tone="neutral"
      action={
        status.cancellable && (
          <Button
            size="compact-xs"
            variant="subtle"
            color="muted"
            onClick={cancel}
          >
            {t("common.cancel")}
          </Button>
        )
      }
    >
      {label}
      {phase === "transferring" && status.total > 0 && (
        <Progress
          aria-label={label}
          mt="space2"
          value={(status.sent / status.total) * 100}
        />
      )}
    </Notice>
  );
}

/** An upload Core could not finish; recovering registers or clears it. */
export const UploadRecovery = ({ recover }: { recover: () => void }) => (
  <Notice
    tone="warn"
    role="status"
    action={
      <Button size="compact-xs" variant="subtle" onClick={recover}>
        {t("examShare.upload.recover")}
      </Button>
    }
  >
    {t("examShare.upload.pending")}
  </Notice>
);
