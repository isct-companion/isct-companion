import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { useWindowEvent } from "@mantine/hooks";
import { t } from "../../i18n";
import type {
  AssignmentState,
  AssignmentWorkspace,
  CreatedWorkspace,
  HandInView,
} from "../../generated/persistence";
import { confirmAction } from "../../components/confirm";
import { useSubmissionGuard } from "../../hooks/use-submission-guard";
import {
  Box,
  Button,
  Card,
  Group,
  SegmentedControl,
  Stack,
  Text,
  TextInput,
} from "@mantine/core";
import { IconButton } from "../../components/ui";
import { wallNow } from "../../lib/clock";
import { HandInDrop } from "./HandInDrop";
import { FileTile, LmsIcon } from "./LmsIcon";
import {
  createWorkspace,
  deleteWorkspace,
  findWorkspace,
  openWorkspace,
  prepareSubmission,
  setWorkspaceSubmission,
  workspaceMissing,
} from "./assignment-workspace";
import type { HandInAvailability } from "../../generated/persistence";

/**
 * Desktop assignment footer: the assignment workspace and a handoff to the official draft upload area.
 */
export function AssignmentWorkspaceFooter({
  assignment,
  state,
  availability,
  dueAt,
  mark,
  submit,
}: {
  assignment: { id: string };
  state: AssignmentState | undefined;
  availability?: HandInAvailability;
  dueAt?: string;
  /** The button that marks the work done, or takes that back. */
  mark?: ReactNode;
  /** Opens the assignment in the LMS; undefined when it has no LMS page. */
  submit?: (preparedUrl?: string) => void;
}) {
  const [view, setView] = useState<HandInView>();
  const workspace = view?.workspace;
  // The workspace on screen, to tell a folder deleted in Finder from one never made.
  const shown = useRef<AssignmentWorkspace | null>(null);
  const [lost, setLost] = useState<string>();
  /** Attachments Core could not download when it created the workspace. */
  const [missing, setMissing] = useState<string[]>([]);
  const { busy, error, run } = useSubmissionGuard();
  const [zipName, setZipName] = useState("");
  const request = useRef(0);
  const load = useCallback(async () => {
    const generation = ++request.current;
    const next = await findWorkspace(assignment.id).catch(() => undefined);
    if (generation !== request.current) return;
    if (!next) {
      setView(undefined);
      return;
    }
    if (next.workspace) setLost(undefined);
    else if (shown.current) setLost(shown.current.name);
    shown.current = next.workspace;
    setView(next);
    // Core answers for the state and dates the assignment has now.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [assignment.id, state, availability]);
  useEffect(() => {
    void load();
    return () => {
      request.current += 1;
    };
  }, [load]);
  useEffect(() => {
    if (!dueAt) return;
    const due = Date.parse(dueAt);
    if (!(due > wallNow())) return;
    let timer: ReturnType<typeof setTimeout>;
    const arm = () => {
      const delay = due - wallNow();
      if (delay <= 0) void load();
      else timer = setTimeout(arm, Math.min(delay, 2_147_483_647));
    };
    arm();
    return () => clearTimeout(timer);
  }, [dueAt, load]);
  // Folders are also edited in Finder and VS Code; look again on return.
  useWindowEvent("focus", () => void load());
  useEffect(() => setZipName(workspace?.zipName ?? ""), [workspace?.zipName]);

  const update = (next: AssignmentWorkspace) => {
    shown.current = next;
    setView((current) => current && { ...current, workspace: next });
  };
  /** A folder that vanished becomes the notice below, not an OS error. */
  const act = (work: () => Promise<unknown>) =>
    run(async () => {
      try {
        await work();
      } catch (cause) {
        if (!workspaceMissing(cause)) throw cause;
        await load();
      }
    });
  /** Whatever creates the folder: what it could not download, then the folder. */
  const create = (work: () => Promise<CreatedWorkspace | null>) =>
    void run(async () => {
      const created = await work();
      if (!created) return;
      setMissing(created.missing.map((file) => file.name));
      await load();
    });
  const prepare = () =>
    act(async () => {
      if (!workspace) return;
      const prepared = await prepareSubmission(workspace.path, assignment.id);
      update(prepared.workspace);
      submit?.(prepared.url);
    });
  const saveSubmission = (zip: boolean, name = zipName) => {
    if (!workspace) return;
    void act(async () =>
      update(await setWorkspaceSubmission(workspace.path, zip, name)),
    );
  };
  const draft = view?.handIn === "prepareDraft";

  return (
    <>
      {workspace && (
        <Card
          component="section"
          maw={520}
          mt="space5"
          p="space6"
          aria-label={t("lms.workspace")}
        >
          <Stack gap="space5">
            <Group component="header" gap="space5" wrap="nowrap">
              <FileTile family="folder" />
              <Box flex={1} miw={0}>
                <Text size="md" fw={600} truncate title={workspace.name}>
                  {workspace.name}
                </Text>
                <Text size="xs" c="muted">
                  {workspace.submitFiles.length
                    ? t("lms.submitCountFiles", {
                        count: workspace.submitFiles.length,
                      })
                    : t("lms.submitIsEmpty")}
                </Text>
              </Box>
              <IconButton
                color="danger"

                label={t("lms.deleteWorkspace")}
                disabled={busy}
                onClick={async () => {
                  if (
                    !(await confirmAction(
                      t("lms.deleteTheWorkspaceNameAnd", {
                        name: workspace.name,
                      }),
                      t("common.delete"),
                    ))
                  )
                    return;
                  void run(async () => {
                    await deleteWorkspace(workspace.path);
                    shown.current = null;
                    await load();
                  });
                }}
              >
                <LmsIcon name="trash" />
              </IconButton>
            </Group>
            <Group gap="space4">
              <Button
                variant="default"
                onClick={() =>
                  void act(() => openWorkspace(workspace.path, "vscode"))
                }
                leftSection={<LmsIcon name="code" size={14} />}
              >
                {t("lms.openInVSCode")}
              </Button>
              <Button
                variant="default"
                onClick={() =>
                  void act(() => openWorkspace(workspace.path, "finder"))
                }
                leftSection={<LmsIcon name="folder" size={14} />}
              >
                {t("lms.openFolder")}
              </Button>
            </Group>
            <Group gap="space4">
              <SegmentedControl
                aria-label={t("lms.handInAs")}
                size="xs"
                value={workspace.zip ? "zip" : "files"}
                onChange={(next) => saveSubmission(next === "zip")}
                data={[
                  { value: "files", label: t("lms.files") },
                  { value: "zip", label: t("lms.zip") },
                ]}
              />
              {workspace.zip && (
                <TextInput
                  w={200}
                  aria-label={t("lms.zipFileName")}
                  value={zipName}
                  spellCheck={false}
                  onChange={(event) => setZipName(event.target.value)}
                  onBlur={() =>
                    zipName !== workspace.zipName && saveSubmission(true)
                  }
                  onKeyDown={(event) => {
                    if (event.key === "Enter") event.currentTarget.blur();
                  }}
                />
              )}
            </Group>
          </Stack>
        </Card>
      )}
      {submit && availability === "prepareDraft" && (
        <HandInDrop assignmentId={assignment.id} busy={busy} add={create} />
      )}
      {draft && (
        <Text size="sm" c="muted" mt="space4">
          {t("lms.filesUploadToTheLMS")}
        </Text>
      )}
      {lost && !workspace && (
        <Text size="sm" c="muted" mt="space4" role="status">
          {t("lms.theWorkspaceFolderNameIs", { name: lost })}
        </Text>
      )}
      <Group component="footer" gap="space2" mt="space4">
        {submit && draft && (
          <Button
            rightSection={<LmsIcon name="external" size={14} />}
            disabled={busy}
            onClick={() => void prepare()}
          >
            {t("lms.prepareInLMS")}
          </Button>
        )}
        {submit && (
          <Button
            variant="subtle"
            rightSection={<LmsIcon name="external" size={14} />}
            onClick={() => submit()}
          >
            {t("lms.viewInLMS")}
          </Button>
        )}
        {view && !workspace && (
          <Button
            variant="subtle"
            disabled={busy}
            onClick={() => create(() => createWorkspace(assignment.id))}
          >
            {t(busy ? "lms.creatingWorkspace" : "lms.createWorkspace")}
          </Button>
        )}
        {mark}
      </Group>
      {missing.length > 0 && (
        <Text size="sm" c="danger" mt="space3" role="status">
          {t("lms.attachmentsNotDownloaded", { names: missing.join(", ") })}
        </Text>
      )}
      {error && (
        <Text size="sm" c="danger" mt="space3" role="alert">
          {error}
        </Text>
      )}
    </>
  );
}
