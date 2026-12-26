import { useEffect, useRef, useState, type ReactNode } from "react";
import { MessageSquareText, Search } from "lucide-react";
import { useDebounceValue } from "usehooks-ts";
import { useNavigate } from "react-router";
import {
  Button,
  Chip,
  EmptyState,
  FoldToggle,
  SearchInput,
  SegmentedControl,
  Select,
  Skeleton,
  Text,
} from "../../components/ui";
import { TitleRow } from "../../components/TitleRow";
import { t } from "../../i18n";
import { paths } from "../../app/routes";
import { useRecords } from "../../platform/records";
import { useFinderDepartments } from "../../platform/finder-query";
import type {
  BrowseFilter,
  BrowsePage,
  BrowseSort,
  BrowseTag,
} from "../../generated/persistence";
import { ExamChrome, Row, Workspace } from "../past-exams/ExamList";
import { MyReviews } from "./MyReviews";
import { ReviewFormDialog, type FormTarget } from "./ReviewFormDialog";
import { SubjectPane, type SubjectTarget } from "./SubjectPane";
import { TakenPane } from "./TakenPane";
import { reviewCall, tagLabel, useIdentityStatus } from "./reviews";
import "../past-exams/past-exams.css";
import "./course-reviews.css";

/** Rows asked for at a time; More asks for the next ones. */
const PAGE = 50;
const browseTags: BrowseTag[] = [
  "noExam",
  "noAttendance",
  "lightWork",
  "openBook",
  "likePastPapers",
];
const sorts: BrowseSort[] = ["reviews", "code"];
const quarters = ["1", "2", "3", "4"];
const emptyFilter: BrowseFilter = {
  query: "",
  department: null,
  offeredThisYear: false,
  quarter: null,
  reviewed: false,
  tags: [],
};

/** What the right pane shows. */
type Pane =
  | { kind: "subject"; target: SubjectTarget }
  | { kind: "taken" }
  | { kind: "mine" };

/** The reviews view of Course Info: the subject list on the left, a
 * subject's page, the person's courses or their own reviews on the right. */
export function CourseReviews({
  active,
  courseId,
  heading,
}: {
  active: boolean;
  /** A course opened from its course page; its subject opens at once. */
  courseId?: string;
  heading: ReactNode;
}) {
  const navigate = useNavigate();
  const identity = useIdentityStatus(active);
  const [pane, setPane] = useState<Pane | undefined>(
    courseId
      ? { kind: "subject", target: { subject: null, courseId } }
      : undefined,
  );
  const [form, setForm] = useState<FormTarget>();
  /** Bumped after a review was sent or deleted: every view reads again. */
  const [generation, setGeneration] = useState(0);
  // Unknown until Core has answered: nothing is said about it meanwhile.
  const ready = identity.status && identity.status.kind === "ready";
  const openSettings = () => void navigate(paths.settings("identity"));
  const chrome = {
    head: (
      <TitleRow nav className="examTitleRow">
        {heading}
        <span className="titleRowSpacer" />
      </TitleRow>
    ),
    foot: (
      <footer className="examFooter">
        <Button
          variant="subtle"
          aria-pressed={pane?.kind === "taken"}
          onClick={() => setPane({ kind: "taken" })}
        >
          {t("courseReviews.reviewTaken")}
        </Button>
        <Button
          variant="subtle"
          aria-pressed={pane?.kind === "mine"}
          onClick={() => setPane({ kind: "mine" })}
        >
          {t("courseReviews.mine")}
        </Button>
      </footer>
    ),
  };
  const shared = {
    ready,
    openSettings,
    openForm: setForm,
    generation,
  };
  return (
    <section
      className="page pastExams courseReviews"
      data-active={active || undefined}
    >
      <ExamChrome.Provider value={chrome}>
        <Workspace>
          <SubjectList
            active={active}
            current={pane?.kind === "subject" ? pane.target : undefined}
            open={(subject) =>
              setPane({
                kind: "subject",
                target: { subject, courseId: null },
              })
            }
          />
          <div className="examPane examDetail">
            {pane?.kind === "subject" ? (
              <SubjectPane
                key={`${pane.target.subject}:${pane.target.courseId}`}
                {...shared}
                target={pane.target}
              />
            ) : pane?.kind === "taken" ? (
              <TakenPane
                {...shared}
                sent={() => setGeneration((value) => value + 1)}
              />
            ) : pane?.kind === "mine" ? (
              <div className="scroll reviewPane">
                <MyReviews
                  generation={generation}
                  ready={ready}
                  openSettings={openSettings}
                  changed={() => setGeneration((value) => value + 1)}
                />
              </div>
            ) : (
              <EmptyState icon={MessageSquareText}>
                {t("courseReviews.pickSubject")}
              </EmptyState>
            )}
          </div>
        </Workspace>
      </ExamChrome.Provider>
      {form && (
        <ReviewFormDialog
          target={form}
          ready={ready}
          openSettings={openSettings}
          close={() => setForm(undefined)}
          changed={() => {
            setForm(undefined);
            setGeneration((value) => value + 1);
          }}
        />
      )}
    </section>
  );
}

/** The searchable subject list with its filters and sort. */
function SubjectList({
  active,
  current,
  open,
}: {
  active: boolean;
  current?: SubjectTarget;
  open: (subject: string) => void;
}) {
  const term = useRecords([])?.selectedTerm;
  const departments = useFinderDepartments(term);
  const [query, setQuery] = useState("");
  const [debounced] = useDebounceValue(query.trim(), 300);
  const [filter, setFilter] = useState(emptyFilter);
  const [sort, setSort] = useState<BrowseSort>("reviews");
  const [filtersOpen, setFiltersOpen] = useState(false);
  const [page, setPage] = useState<BrowsePage>();
  const [loadingMore, setLoadingMore] = useState(false);
  const seq = useRef(0);
  const shownFilter = { ...filter, query: debounced };
  const key = JSON.stringify([shownFilter, sort]);
  useEffect(() => {
    if (!active) return;
    const current = ++seq.current;
    const [filter, sort] = JSON.parse(key) as [BrowseFilter, BrowseSort];
    void reviewCall({
      kind: "browse",
      filter,
      sort,
      offset: 0,
      limit: PAGE,
    }).then((answer) => {
      if (current !== seq.current) return;
      setPage(answer?.kind === "browse" ? answer.page : undefined);
    });
  }, [active, key]);
  const more = async () => {
    if (!page) return;
    const current = seq.current;
    setLoadingMore(true);
    const answer = await reviewCall({
      kind: "browse",
      filter: shownFilter,
      sort,
      offset: page.rows.length,
      limit: PAGE,
    });
    setLoadingMore(false);
    if (current !== seq.current || answer?.kind !== "browse") return;
    setPage({ ...answer.page, rows: [...page.rows, ...answer.page.rows] });
  };
  const change = (patch: Partial<BrowseFilter>) =>
    setFilter((all) => ({ ...all, ...patch }));
  const checks = [
    filter.offeredThisYear && "offeredThisYear",
    filter.reviewed && "reviewed",
  ].filter((value): value is string => !!value);
  return (
    <div className="examPane">
      <SearchInput
        value={query}
        onChange={setQuery}
        placeholder={t("courseReviews.search")}
        aria-label={t("courseReviews.search")}
      />
      <div className="reviewListTools">
        <FoldToggle
          open={filtersOpen}
          onToggle={() => setFiltersOpen(!filtersOpen)}
        >
          {t("common.filter")}
        </FoldToggle>
        <SegmentedControl
          size="xs"
          value={sort}
          onChange={(next) => setSort(next as BrowseSort)}
          data={sorts.map((value) => ({
            value,
            label: t(`courseReviews.sort.${value}`),
          }))}
        />
      </div>
      {filtersOpen && (
        <div className="reviewFilters">
          <Select
            searchable
            label={t("courseReviews.filter.department")}
            value={filter.department ?? ""}
            onChange={(value) => change({ department: value || null })}
            data={[
              { value: "", label: "—" },
              ...departments.map((item) => ({
                value: item.unitCode,
                label: item.name,
              })),
            ]}
          />
          <div className="reviewFilterLine">
            <Text size="xs" c="dimmed">
              {t("courseReviews.filter.quarter")}
            </Text>
            <SegmentedControl
              size="xs"
              allowDeselect
              aria-label={t("courseReviews.filter.quarter")}
              value={filter.quarter === null ? "" : String(filter.quarter)}
              onChange={(value) =>
                change({ quarter: value ? Number(value) : null })
              }
              data={quarters.map((value) => ({
                value,
                label: `${value}Q`,
              }))}
            />
          </div>
          <Chip.Group
            value={checks}
            onChange={(values) =>
              change({
                offeredThisYear: values.includes("offeredThisYear"),
                reviewed: values.includes("reviewed"),
              })
            }
          >
            <Chip value="offeredThisYear">
              {t("courseReviews.filter.offeredThisYear")}
            </Chip>
            <Chip value="reviewed">{t("courseReviews.filter.reviewed")}</Chip>
          </Chip.Group>
          <Chip.Group
            value={filter.tags}
            onChange={(values) => change({ tags: values as BrowseTag[] })}
          >
            {browseTags.map((tag) => (
              <Chip key={tag} value={tag}>
                {t(`courseReviews.filter.${tag}`)}
              </Chip>
            ))}
          </Chip.Group>
        </div>
      )}
      {page?.reviewedOnly && (
        <Text size="xs" c="dimmed">
          {t("courseReviews.reviewedOnly")}
        </Text>
      )}
      <div className="scroll">
        {!page ? (
          <Skeleton count={6} />
        ) : page.rows.length ? (
          <>
            <ul className="examList">
              {page.rows.map((row) => (
                <Row
                  key={row.subject}
                  title={row.title}
                  current={current?.subject === row.subject}
                  meta={[
                    row.codes.join(" / "),
                    row.teachers.join(" / "),
                    row.people > 0 &&
                      t("courseReviews.people", { count: row.people }),
                    ...row.tags.map(tagLabel),
                    row.matchedTeachers.length > 0 &&
                      t("courseReviews.matchedTeachers", {
                        teachers: row.matchedTeachers.join(" / "),
                      }),
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                  onClick={() => open(row.subject)}
                />
              ))}
            </ul>
            {page.rows.length < page.total && (
              <Button
                className="examMore"
                variant="subtle"
                loading={loadingMore}
                onClick={() => void more()}
              >
                {t("examShare.more")}
              </Button>
            )}
          </>
        ) : (
          <EmptyState compact icon={Search}>
            {t("examShare.noSubjects")}
          </EmptyState>
        )}
      </div>
    </div>
  );
}
