import { useEffect, useRef, useState } from "react";
import { Button, ErrorBanner, Skeleton, Text } from "../../components/ui";
import { t } from "../../i18n";
import type { ReviewTexts, SubjectReviews } from "../../generated/persistence";
import { NeedIdentity } from "./NeedIdentity";
import type { FormTarget } from "./ReviewFormDialog";
import { Comments } from "./ReviewTexts";
import { TeacherReviews } from "./TeacherReviews";
import { reviewCall } from "./reviews";

/** How a subject page is opened: from a course, or from the list. */
export type SubjectTarget = { subject: string | null; courseId: string | null };

/** One subject's page: a teacher and years to pick, what was said of them, and
 * their comments. Without `openForm` it only shows them, in a panel that
 * already names the course. */
export function SubjectPane({
  target,
  ready,
  openSettings,
  openForm,
  generation = 0,
}: {
  target: SubjectTarget;
  /** Whether the identity is ready; unknown while it is read. */
  ready?: boolean;
  openSettings: () => void;
  openForm?: (target: FormTarget) => void;
  generation?: number;
}) {
  const [page, setPage] = useState<SubjectReviews>();
  const [failed, setFailed] = useState(false);
  const [texts, setTexts] = useState<ReviewTexts>();
  const [reading, setReading] = useState(false);
  const seq = useRef(0);
  const read = async (subject: string) => {
    const current = seq.current;
    setReading(true);
    const answer = await reviewCall({ kind: "texts", subject });
    setReading(false);
    if (current === seq.current && answer?.kind === "texts")
      setTexts(answer.texts);
  };
  const load = async () => {
    const current = ++seq.current;
    setFailed(false);
    const answer = await reviewCall({
      kind: "subject",
      subject: target.subject,
      courseId: target.courseId,
    });
    if (current !== seq.current) return;
    if (answer?.kind !== "subject") return setFailed(true);
    setPage(answer.page);
    setTexts(undefined);
    // Comments read today take nothing more.
    if (answer.page.textsRead && answer.page.texts > 0)
      await read(answer.page.subject);
  };
  useEffect(() => {
    void load();
  }, [generation]);
  if (!page)
    return failed ? (
      <ErrorBanner onRetry={() => void load()}>
        {t("courseReviews.loadFailed")}
      </ErrorBanner>
    ) : (
      <Skeleton count={5} />
    );
  return (
    <div className={openForm ? "scroll reviewPane" : "reviewInPanel"}>
      <header className="reviewHeader">
        {openForm && <h2>{page.title}</h2>}
        <small>
          {[
            page.codes.join(" / "),
            page.fileDay && t("courseReviews.fileDay", { day: page.fileDay }),
          ]
            .filter(Boolean)
            .join(" · ")}
        </small>
        {openForm && ready && (
          <Button
            variant="light"
            onClick={() =>
              openForm({ subject: page.subject, courseId: target.courseId })
            }
          >
            {t(page.reviewed ? "courseReviews.edit" : "courseReviews.write")}
          </Button>
        )}
      </header>
      {page.needsIdentity && <NeedIdentity openSettings={openSettings} />}
      {page.blocks.length > 0 && page.classUnreviewed.length > 0 && (
        <Text>
          {t("courseReviews.classUnreviewed", {
            teachers: page.classUnreviewed.join("・"),
          })}
        </Text>
      )}
      {page.blocks.length > 0 ? (
        <TeacherReviews
          blocks={page.blocks}
          comments={(period) => (
            <Comments
              shown={period.texts}
              texts={texts}
              loading={reading}
              show={() => void read(page.subject)}
              hide={async (id) => {
                if (!(await reviewCall({ kind: "hide", id }))) return;
                setTexts(
                  (all) =>
                    all && {
                      ...all,
                      texts: all.texts.filter((text) => text.id !== id),
                    },
                );
              }}
            />
          )}
        />
      ) : (
        !page.needsIdentity && <Text c="dimmed">{t("courseReviews.none")}</Text>
      )}
    </div>
  );
}
