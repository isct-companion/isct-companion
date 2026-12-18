import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Alert,
  Button,
  ErrorBanner,
  FoldToggle,
  Menu,
  Popover,
  Select,
  Skeleton,
  Tag,
  Text,
} from "../../components/ui";
import { notify } from "../../components/notifications/notify";
import { t } from "../../i18n";
import type {
  GradeBands,
  ReportReason,
  ReviewText,
  ReviewTexts,
  SourceBlock,
  SubjectReviews,
  TagCount,
  TeacherBlock,
} from "../../generated/persistence";
import type { FormTarget } from "./ReviewFormDialog";
import { reasonLabel, reviewCall, rowLabel, tagLabel } from "./reviews";

/** How a subject page is opened: from a course, or from the list. */
export type SubjectTarget = { subject: string | null; courseId: string | null };

const REPORT_REASONS: ReportReason[] = [
  "attack",
  "vulgar",
  "discrimination",
  "privacy",
  "off-topic",
  "exam-answers",
  "advertising",
];

/** Shown where reading or writing needs the identity: why, and the way to
 * Settings → Anonymous identity. */
export function NeedIdentity({ openSettings }: { openSettings: () => void }) {
  return (
    <Alert tone="accent" className="reviewNotice">
      <p>{t("courseReviews.needIdentity")}</p>
      <Button variant="subtle" size="compact-sm" onClick={openSettings}>
        {t("courseReviews.setUpIdentity")}
      </Button>
    </Alert>
  );
}

/** One subject's page: what earlier years and the app's reviewers said,
 * the grades they gave, and their comments behind one Show. */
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
  const [teacher, setTeacher] = useState<string | null>(null);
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
      teacher,
    });
    if (current !== seq.current) return;
    if (answer?.kind === "subject") setPage(answer.page);
    else setFailed(true);
  };
  useEffect(() => {
    void load();
  }, [teacher, generation]);
  if (!page)
    return failed ? (
      <ErrorBanner onRetry={() => void load()}>
        {t("examShare.loadFailed")}
      </ErrorBanner>
    ) : (
      <Skeleton count={5} />
    );
  const apart = page.blocks.some((block) => block.sources.length > 1);
  const empty = !page.blocks.length && !page.grades;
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
      {ready === false && <NeedIdentity openSettings={openSettings} />}
      {/* No class to compare with: every teacher, filterable. */}
      {target.courseId === null && page.teachers.length > 1 && (
        <Select
          className="reviewTeacherFilter"
          label={t("courseReviews.teachers")}
          value={teacher ?? ""}
          onChange={(value) => setTeacher(value || null)}
          data={[
            { value: "", label: t("courseReviews.group.all") },
            ...page.teachers.map((name) => ({ value: name, label: name })),
          ]}
        />
      )}
      {empty && <Text c="dimmed">{t("courseReviews.none")}</Text>}
      {apart && (
        <Text size="xs" c="dimmed">
          {t("courseReviews.sourcesApart")}
        </Text>
      )}
      {page.blocks.map((block) => (
        <TeacherSection
          key={`${block.group}:${block.teachers.join("/")}`}
          block={block}
        />
      ))}
      {page.grades && <Grades grades={page.grades} />}
      <Texts
        page={page}
        ready={ready}
        openSettings={openSettings}
        generation={generation}
      />
    </div>
  );
}

/** One teacher group's sources; other teachers' start folded. */
function TeacherSection({ block }: { block: TeacherBlock }) {
  const [open, setOpen] = useState(block.group !== "otherTeachers");
  const title = [
    t(`courseReviews.group.${block.group}`),
    block.teachers.join(" / "),
  ]
    .filter(Boolean)
    .join(" · ");
  return (
    <section className="reviewBlock">
      {block.group === "otherTeachers" ? (
        <FoldToggle open={open} onToggle={() => setOpen(!open)}>
          {title}
        </FoldToggle>
      ) : (
        <h3>{title}</h3>
      )}
      {open &&
        block.sources.map((source) => (
          <Source key={source.source} source={source} />
        ))}
    </section>
  );
}

function Source({ source }: { source: SourceBlock }) {
  const years =
    source.firstYear !== null && source.lastYear !== null
      ? source.firstYear === source.lastYear
        ? String(source.firstYear)
        : t("courseReviews.years", {
            first: source.firstYear,
            last: source.lastYear,
          })
      : undefined;
  return (
    <div className="reviewSource">
      <div className="reviewSourceHead">
        <b>{t(`courseReviews.source.${source.source}`)}</b>
        <small>
          {[
            t(
              source.source === "app"
                ? "courseReviews.people"
                : "courseReviews.atLeastPeople",
              { count: source.people },
            ),
            years,
          ]
            .filter(Boolean)
            .join(" · ")}
        </small>
      </div>
      {source.source === "pastEarly" && (
        <Text size="xs" c="dimmed">
          {t("courseReviews.source.pastEarlyNote")}
        </Text>
      )}
      <dl className="reviewRows">
        {source.rows.map((row) => (
          <div key={row.row}>
            <dt>{rowLabel(row.row)}</dt>
            <dd>
              {row.tags.map((tag) => (
                <TagCountButton key={tag.tag} tag={tag} />
              ))}
            </dd>
          </div>
        ))}
      </dl>
      {source.viewsHeldBack && (
        <Text size="xs" c="dimmed">
          {t("courseReviews.viewsHeldBack")}
        </Text>
      )}
    </div>
  );
}

/** A tag and how many said it; a press shows who said it, by year. */
function TagCountButton({ tag }: { tag: TagCount }) {
  return (
    <Popover position="bottom-start" withArrow>
      <Popover.Target>
        <Tag component="button" className="reviewTag">
          {tagLabel(tag.tag)} <span className="num">{tag.count}</span>
        </Tag>
      </Popover.Target>
      <Popover.Dropdown className="reviewYears">
        <b>{t("courseReviews.tagYears")}</b>
        <dl>
          {tag.years.map((year) => (
            <div key={year.year ?? "none"}>
              <dt>{year.year ?? t("courseReviews.noYear")}</dt>
              <dd className="num">{year.count}</dd>
            </div>
          ))}
        </dl>
      </Popover.Dropdown>
    </Popover>
  );
}

/** Self-reported grades in seven equal-width bars, with their counts. */
function Grades({ grades }: { grades: GradeBands }) {
  const most = Math.max(1, ...grades.counts);
  return (
    <section className="reviewBlock">
      <h3>{t("courseReviews.grades")}</h3>
      <ol className="reviewGrades">
        {grades.labels.map((band, index) => {
          const count = grades.counts[index] ?? 0;
          return (
            <li key={band}>
              <span className="num">{count}</span>
              <i style={{ blockSize: `${(count / most) * 100}%` }} />
              <small className="num">{band}</small>
            </li>
          );
        })}
      </ol>
      <Text size="xs" c="dimmed">
        {t("courseReviews.gradesVoluntary")}
      </Text>
      {grades.few && (
        <Text size="xs" c="dimmed">
          {t("courseReviews.gradesFew", { count: grades.total })}
        </Text>
      )}
    </section>
  );
}

/** The comments: a count and Show; the first look of the day at a subject
 * counts against the day's reads, so that is said before. */
function Texts({
  page,
  ready,
  openSettings,
  generation,
}: {
  page: SubjectReviews;
  ready?: boolean;
  openSettings: () => void;
  generation: number;
}) {
  const [texts, setTexts] = useState<ReviewTexts>();
  const [loading, setLoading] = useState(false);
  // A send or delete may change the comments; they are asked for again.
  useEffect(() => setTexts(undefined), [generation]);
  if (!page.texts) return null;
  const show = async () => {
    setLoading(true);
    const answer = await reviewCall({ kind: "texts", subject: page.subject });
    setLoading(false);
    if (answer?.kind === "texts") setTexts(answer.texts);
  };
  return (
    <section className="reviewBlock">
      <h3>{t("courseReviews.texts", { count: page.texts })}</h3>
      {!texts ? (
        ready === false ? (
          <NeedIdentity openSettings={openSettings} />
        ) : (
          <div className="reviewTextsGate">
            {!page.textsRead && (
              <Text size="xs" c="dimmed">
                {t("courseReviews.textsCount", { limit: page.readLimit })}
              </Text>
            )}
            <Button
              variant="default"
              loading={loading}
              disabled={!ready}
              onClick={() => void show()}
            >
              {t("courseReviews.showTexts")}
            </Button>
          </div>
        )
      ) : (
        <>
          {texts.readsLeft !== null && (
            <Text size="xs" c="dimmed">
              {t("courseReviews.readsLeft", { count: texts.readsLeft })}
            </Text>
          )}
          <ul className="reviewTexts">
            {texts.texts.map((text) => (
              <TextItem
                key={text.id}
                text={text}
                hidden={() =>
                  setTexts({
                    ...texts,
                    texts: texts.texts.filter((item) => item.id !== text.id),
                  })
                }
              />
            ))}
          </ul>
        </>
      )}
    </section>
  );
}

/** One anonymous comment, in a machine translation when the UI language
 * has one, with Report and Hide. */
function TextItem({ text, hidden }: { text: ReviewText; hidden: () => void }) {
  const { i18n } = useTranslation();
  const translation =
    text.lang === i18n.language ? undefined : text.translations[i18n.language];
  const [original, setOriginal] = useState(false);
  const translated = translation !== undefined && !original;
  return (
    <li className="reviewText">
      <div className="reviewTextHead">
        <b>{t("courseReviews.anonymous")}</b>
        {translated && (
          <Text size="xs" c="dimmed">
            {t("courseReviews.machineTranslation")}
          </Text>
        )}
        <span className="titleRowSpacer" />
        {translation !== undefined && (
          <Button
            variant="subtle"
            size="compact-sm"
            onClick={() => setOriginal(!original)}
          >
            {t(
              translated
                ? "courseReviews.showOriginal"
                : "courseReviews.machineTranslation",
            )}
          </Button>
        )}
        <Menu position="bottom-end">
          <Menu.Target>
            <Button variant="subtle" size="compact-sm" color="gray">
              {t("courseReviews.report")}
            </Button>
          </Menu.Target>
          <Menu.Dropdown>
            {REPORT_REASONS.map((reason) => (
              <Menu.Item
                key={reason}
                onClick={async () => {
                  const answer = await reviewCall({
                    kind: "report",
                    id: text.id,
                    reason,
                  });
                  if (answer) notify.info(t("courseReviews.reported"));
                }}
              >
                {reasonLabel(reason)}
              </Menu.Item>
            ))}
          </Menu.Dropdown>
        </Menu>
        <Button
          variant="subtle"
          size="compact-sm"
          color="gray"
          onClick={async () => {
            if (await reviewCall({ kind: "hide", id: text.id })) hidden();
          }}
        >
          {t("courseReviews.hide")}
        </Button>
      </div>
      <p>{translated ? translation : text.body}</p>
    </li>
  );
}
