import { useEffect, useRef, useState } from "react";
import { Button, ErrorBanner, Skeleton, Text } from "../../components/ui";
import { t } from "../../i18n";
import type { SubjectReviews } from "../../generated/persistence";
import { NeedIdentity } from "./NeedIdentity";
import type { FormTarget } from "./ReviewFormDialog";
import { Texts } from "./ReviewTexts";
import { TeacherBlocks } from "./TeacherBlocks";
import { reviewCall } from "./reviews";

/** How a subject page is opened: from a course, or from the list. */
export type SubjectTarget = { subject: string | null; courseId: string | null };

/** One subject's page: what was said of each teacher, the grades
 * they gave, and the comments behind one Show. */
export function SubjectPane({
  target,
  ready,
  openSettings,
  openForm,
  generation,
}: {
  target: SubjectTarget;
  /** Whether the identity is ready; unknown while it is read. */
  ready?: boolean;
  openSettings: () => void;
  openForm: (target: FormTarget) => void;
  generation: number;
}) {
  const [page, setPage] = useState<SubjectReviews>();
  const [failed, setFailed] = useState(false);
  const seq = useRef(0);
  const load = async () => {
    const current = ++seq.current;
    setFailed(false);
    const answer = await reviewCall({
      kind: "subject",
      subject: target.subject,
      courseId: target.courseId,
    });
    if (current !== seq.current) return;
    if (answer?.kind === "subject") setPage(answer.page);
    else setFailed(true);
  };
  useEffect(() => {
    void load();
  }, [generation]);
  if (!page)
    return failed ? (
      <ErrorBanner onRetry={() => void load()}>
        {t("examShare.loadFailed")}
      </ErrorBanner>
    ) : (
      <Skeleton count={5} />
    );
  return (
    <div className="scroll reviewPane">
      <header className="reviewHeader">
        <h2>{page.title}</h2>
        <small>
          {[
            page.codes.join(" / "),
            page.fileDay && t("courseReviews.fileDay", { day: page.fileDay }),
          ]
            .filter(Boolean)
            .join(" · ")}
        </small>
        {ready && (
          <Button
            variant="light"
            onClick={() =>
              openForm({ subject: page.subject, courseId: target.courseId })
            }
          >
            {t("courseReviews.write")}
          </Button>
        )}
      </header>
      {page.needsIdentity && <NeedIdentity openSettings={openSettings} />}
      {page.blocks.length > 0 ? (
        <TeacherBlocks blocks={page.blocks} />
      ) : (
        !page.needsIdentity && <Text c="dimmed">{t("courseReviews.none")}</Text>
      )}
      <Texts
        page={page}
        ready={ready}
        openSettings={openSettings}
        generation={generation}
      />
    </div>
  );
}
