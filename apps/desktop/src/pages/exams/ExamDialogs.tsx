import { ChevronLeft, ChevronRight, Search, X } from "lucide-react";
import { useEffect, useState } from "react";
import { desktopBridge } from "../../api/native";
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
import { IconButton, Modal, Notice, RemovablePill } from "../../components/ui";
import { lookup, t, type MessageKey } from "../../i18n";
import type {
  ExamAction,
  ExamAnswer,
  ExamAnswerSource,
  ExamChoices,
  ExamOccasion,
  ExamProvenance,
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
  const [classId, setClassId] = useState("");
  const [year, setYear] = useState("");
  const [occasion, setOccasion] = useState("");
  const [role, setRole] = useState("");
  const [description, setDescription] = useState("");
  const [sending, setSending] = useState(false);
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
        onSubmit={async (event) => {
          event.preventDefault();
          setSending(true);
          await submit({
            subjectCode: subject.subject.code,
            classId: Number(classId) || null,
            academicYear: Number(year) || null,
            occasion: (occasion || null) as ExamOccasion | null,
            wantedRole: (role || null) as ExamRole | null,
            description: description.trim(),
          });
          setSending(false);
        }}
      >
        <Stack>
          {classes.length > 1 && (
            <Select
              label={t("examShare.class")}
              value={classId}
              onChange={(value) => value !== null && setClassId(value)}
              data={[
                { value: "", label: t("examShare.allClasses") },
                ...classes,
              ]}
            />
          )}
          <SimpleGrid cols={2} spacing="space6">
            <Select
              label={t("examShare.year")}
              value={year}
              onChange={(value) => value !== null && setYear(value)}
              data={[
                { value: "", label: t("examShare.allYears") },
                ...years(choices),
              ]}
            />
            <Select
              label={t("examShare.occasion")}
              value={occasion}
              onChange={(value) => value !== null && setOccasion(value)}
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
              value={role || "any"}
              onChange={(value) => setRole(value === "any" ? "" : value)}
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
            value={description}
            onChange={(e) => setDescription(e.currentTarget.value)}
          />
          <Group justify="flex-end" gap="space4">
            <Button variant="subtle" color="muted" onClick={close}>
              {t("common.cancel")}
            </Button>
            <Button type="submit" loading={sending}>
              {t("examShare.sendRequest")}
            </Button>
          </Group>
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
  const [reason, setReason] = useState(choices.reportReasons.at(0));
  const [detail, setDetail] = useState("");
  const [sending, setSending] = useState(false);
  return (
    <Modal opened onClose={close} title={t("examShare.report")}>
      <form
        onSubmit={async (event) => {
          event.preventDefault();
          if (!reason) return;
          setSending(true);
          await submit(reason, detail.trim());
          setSending(false);
        }}
      >
        <Stack>
          <Radio.Group
            label={t("examShare.reportReason")}
            value={reason ?? ""}
            onChange={(value) => setReason(value as ExamReportReason)}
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
            value={detail}
            onChange={(e) => setDetail(e.currentTarget.value)}
          />
          <Group justify="flex-end" gap="space4">
            <Button variant="subtle" color="muted" onClick={close}>
              {t("common.cancel")}
            </Button>
            <Button type="submit" color="danger" loading={sending}>
              {t("examShare.sendReport")}
            </Button>
          </Group>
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
  const [files, setFiles] = useState<ExamUploadFile[]>([]);
  const [form, setForm] = useState(initial);
  const [query, setQuery] = useState("");
  const [matches, setMatches] = useState<ExamSubject[]>();
  const [choosing, setChoosing] = useState(false);
  const [finding, setFinding] = useState(false);
  const [pickerError, setPickerError] = useState("");
  const { draft } = form;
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
    setForm((previous) => ({
      ...previous,
      draft: { ...previous.draft, ...change },
    }));

  /** Core applies the edits that follow a rule and answers the whole form. */
  const edit = async (change: ExamUploadEdit) => {
    setFinding(true);
    try {
      const answer = await run({ kind: "editUpload", form, edit: change });
      if (answer?.kind === "uploadForm") setForm(answer.value);
      return answer?.kind === "uploadForm";
    } finally {
      setFinding(false);
    }
  };

  const chooseFiles = async () => {
    setChoosing(true);
    setPickerError("");
    try {
      const pick = desktopBridge?.examUploadPickFiles;
      if (!pick) throw new Error(t("examShare.upload.failedFiles"));
      const picked = await pick(t("examShare.upload.chooseFiles"));
      // Each pick adds pages after the ones already chosen; a file picked
      // again keeps its place.
      if (picked)
        setFiles((previous) => [
          ...previous,
          ...picked.filter(
            (file) => !previous.some(({ path }) => path === file.path),
          ),
        ]);
    } catch (failure) {
      setPickerError(errorText(failure));
    } finally {
      setChoosing(false);
    }
  };

  /** Pages go into the PDF in this order; a chip moves one place. */
  const move = (from: number, to: number) =>
    setFiles((previous) => {
      const next = previous.slice();
      [next[from], next[to]] = [next[to], next[from]];
      return next;
    });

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

  const setName = (
    index: number,
    key: "familyName" | "givenName",
    value: string,
  ) =>
    update({
      newTeachers: draft.newTeachers.map((entry, position) =>
        position === index ? { ...entry, [key]: value } : entry,
      ),
    });

  return (
    <Modal
      opened
      onClose={() => {
        if (!waiting) close();
      }}
      closeOnClickOutside={false}
      closeOnEscape={!waiting}
      withCloseButton={!waiting}
      size="lg"
      title={
        form.request
          ? t("examShare.upload.answerRequest")
          : t("examShare.uploadTitle", {
              subject: form.subjects[0]?.subject.name ?? "",
            })
      }
    >
      <form
        onSubmit={(event) => {
          event.preventDefault();
          if (canSubmit) void submit({ kind: "upload", files, draft });
        }}
      >
        <Stack>
          <Input.Wrapper
            label={t("examShare.uploadFiles")}
            description={t("examShare.upload.fileSelection")}
            error={pickerError || undefined}
          >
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
                        onClick={() => move(index, index - 1)}
                      >
                        <ChevronLeft size={12} aria-hidden />
                      </IconButton>
                      <IconButton
                        size="xs"
                        label={t("examShare.upload.moveLater")}
                        disabled={disabled || index + 1 === files.length}
                        aria-label={`${t("examShare.upload.moveLater")} ${file.name}`}
                        onClick={() => move(index, index + 1)}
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
                      onClick={() =>
                        setFiles(files.filter(({ path }) => path !== file.path))
                      }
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
              {form.subjects.map(({ subject, removable }) =>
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
              form.subjects.length < limits.subjects) && (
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
              value={draft.roleText}
              onChange={(e) => update({ roleText: e.currentTarget.value })}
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
                value={draft.occasion}
                placeholder={t("examShare.upload.pickOccasion")}
                disabled={disabled}
                onChange={(value) =>
                  update({ occasion: value as ExamOccasion })
                }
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
              value={draft.occasionText}
              onChange={(e) => update({ occasionText: e.currentTarget.value })}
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
            {form.teachers.length > 0 && (
              <Chip.Group
                multiple
                value={draft.teacherIds}
                onChange={(ids) => {
                  if (limits.teachers === null || ids.length <= limits.teachers)
                    update({ teacherIds: ids });
                }}
              >
                <Group gap="space3" mt="space3">
                  {form.teachers.map((teacher) => (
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
            {draft.newTeachers.map((teacher, index) => (
              <Group key={index} mt="space3" wrap="nowrap">
                <TextInput
                  flex={1}
                  aria-label={t("examShare.upload.familyName")}
                  placeholder={t("examShare.upload.familyName")}
                  maxLength={hint(limits.metadataText)}
                  value={teacher.familyName}
                  disabled={teachersDisabled}
                  onChange={(e) =>
                    setName(index, "familyName", e.currentTarget.value)
                  }
                />
                <TextInput
                  flex={1}
                  aria-label={t("examShare.upload.givenName")}
                  placeholder={t("examShare.upload.givenName")}
                  maxLength={hint(limits.metadataText)}
                  value={teacher.givenName}
                  disabled={teachersDisabled}
                  onChange={(e) =>
                    setName(index, "givenName", e.currentTarget.value)
                  }
                />
                <IconButton
                  label={t("common.remove")}
                  disabled={teachersDisabled}
                  onClick={() =>
                    update({
                      newTeachers: draft.newTeachers.filter(
                        (_, position) => position !== index,
                      ),
                    })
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
                update({
                  newTeachers: [
                    ...draft.newTeachers,
                    { familyName: "", givenName: "" },
                  ],
                })
              }
            >
              {t("examShare.upload.newTeacher")}
            </Button>
          </Input.Wrapper>
          <Input.Wrapper label={t("examShare.upload.provenance")}>
            <SegmentedControl
              value={draft.provenance}
              disabled={disabled}
              onChange={(value) =>
                update({ provenance: value as ExamProvenance })
              }
              data={choices.provenances.map((value) => ({
                value,
                label: t(`examShare.upload.${value}` as MessageKey),
              }))}
            />
          </Input.Wrapper>
          {answerSources.length > 0 && (
            <Input.Wrapper label={t("examShare.upload.answerSource")}>
              <SegmentedControl
                value={draft.answerSource ?? ""}
                disabled={disabled}
                onChange={(value) =>
                  update({ answerSource: value as ExamAnswerSource })
                }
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
              value={draft.variant}
              onChange={(e) => update({ variant: e.currentTarget.value })}
            />
            <TextInput
              label={t("examShare.upload.note")}
              maxLength={hint(limits.note)}
              disabled={disabled}
              value={draft.note}
              onChange={(e) => update({ note: e.currentTarget.value })}
            />
          </SimpleGrid>
          <Text size="sm" c="muted">
            {t("examShare.uploadPublic")}
          </Text>
          {/* An empty selection is where the dialog starts, not a mistake;
              the disabled send button says enough. */}
          {readiness?.reasonKey &&
            !(
              files.length === 0 &&
              readiness.reasonKey === "error.exam-share-upload-no-files"
            ) &&
            !pending &&
            !running && (
              <Text size="sm" c="danger" role="status">
                {lookup(readiness.reasonKey)}
              </Text>
            )}
          {running && <UploadProgress status={status} cancel={cancel} />}
          {pending && !running && (
            <UploadRecovery
              recover={() => void submit({ kind: "recoverUpload" })}
            />
          )}
          <Group justify="flex-end" gap="space4">
            <Button
              variant="subtle"
              color="muted"
              disabled={waiting}
              onClick={close}
            >
              {t("common.cancel")}
            </Button>
            <Button type="submit" loading={running} disabled={!canSubmit}>
              {t("examShare.upload.title")}
            </Button>
          </Group>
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
