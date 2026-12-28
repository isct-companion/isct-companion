import { useEffect, useRef, useState, type ReactNode } from "react";
import { MessageSquareText, Search } from "lucide-react";
import { useDebounceValue } from "usehooks-ts";
import { useNavigate } from "react-router";
import {
  Button,
  Chip,
  EmptyState,
  ErrorBanner,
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
  BrowseTag,
} from "../../generated/persistence";
import { ExamChrome, Row, Workspace } from "../past-exams/ExamList";
import { MyReviews } from "./MyReviews";
import { ReviewFormDialog, type FormTarget } from "./ReviewFormDialog";
import { SubjectPane, type SubjectTarget } from "./SubjectPane";
import { useQuickAnswers } from "./quick-answers";
import { TakenPane } from "./TakenPane";
import { reviewCall, tagLabel, useIdentityStatus } from "./reviews";
import "../past-exams/past-exams.css";
import "./course-reviews.css";

/** Rows asked for at a time; More asks for the next ones. */
const PAGE = 50;
const quarters = ["1", "2", "3", "4"];
const emptyFilter: BrowseFilter = {
  query: "",
  department: null,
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
  viewSwitch,
}: {
  active: boolean;
  viewSwitch: ReactNode;
}) {
  const navigate = useNavigate();
  const identity = useIdentityStatus(active);
  const [chosen, setPane] = useState<Pane>();
  const [form, setForm] = useState<FormTarget>();
  const answers = useQuickAnswers();
  /** Bumped after a review was sent or deleted: every view reads again. */
  const [generation, setGeneration] = useState(0);
  // Unknown until Core has answered: nothing is said about it meanwhile.
  const ready = identity.status && identity.status.kind === "ready";
  // Without an identity there is nothing of the person's to open.
  const own = ready !== false;
  const pane = own || chosen?.kind === "subject" ? chosen : undefined;
  const identityGone = () => void identity.refresh();
  const openSettings = () => void navigate(paths.settings("identity"));
  const chrome = {
    head: (
      <>
        <TitleRow nav className="examTitleRow">
          <h1>{t("courseInfo.title")}</h1>
          <span className="titleRowSpacer" />
        </TitleRow>
        {viewSwitch}
      </>
    ),
    foot: own && (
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
  const shared = { ready, openForm: setForm, generation };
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
            open={(target) => setPane({ kind: "subject", target })}
          />
          <div className="examPane examDetail">
            {pane?.kind === "subject" ? (
              <SubjectPane
                key={`${pane.target.subject}:${pane.target.courseId}`}
                {...shared}
                openSettings={openSettings}
                target={pane.target}
              />
            ) : pane?.kind === "taken" ? (
              <TakenPane
                {...shared}
                identityGone={identityGone}
                answers={answers}
                openSubject={(target) => setPane({ kind: "subject", target })}
                sent={() => setGeneration((value) => value + 1)}
              />
            ) : pane?.kind === "mine" ? (
              <div className="scroll reviewPane">
                <MyReviews
                  generation={generation}
                  identityGone={identityGone}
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
      {form && own && (
        <ReviewFormDialog
          target={form}
          close={() => setForm(undefined)}
          changed={() => {
            // Closed while it was sent, another form may be open by now.
            setForm((open) => (open === form ? undefined : open));
            setGeneration((value) => value + 1);
          }}
        />
      )}
    </section>
  );
}

/** The searchable subject list with its filters. */
function SubjectList({
  active,
  current,
  open,
}: {
  active: boolean;
  current?: SubjectTarget;
  open: (target: SubjectTarget) => void;
}) {
  const term = useRecords([])?.selectedTerm;
  const departments = useFinderDepartments(term);
  const [query, setQuery] = useState("");
  const [debounced] = useDebounceValue(query.trim(), 300);
  const [filter, setFilter] = useState(emptyFilter);
  const [filtersOpen, setFiltersOpen] = useState(false);
  /** The rows shown, and the search they answer. */
  const [listed, setListed] = useState<{ key: string; page: BrowsePage }>();
  const page = listed?.page;
  const [failed, setFailed] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  const seq = useRef(0);
  const shownFilter = { ...filter, query: debounced };
  const key = JSON.stringify(shownFilter);
  const load = async () => {
    const current = ++seq.current;
    const filter = JSON.parse(key) as BrowseFilter;
    setFailed(false);
    const answer = await reviewCall({
      kind: "browse",
      filter,
      offset: 0,
      limit: PAGE,
    });
    if (current !== seq.current) return;
    if (answer?.kind === "browse") setListed({ key, page: answer.page });
    else setFailed(true);
  };
  useEffect(() => {
    if (active) void load();
  }, [active, key]);
  const more = async () => {
    // The rows shown until a new search answers have no next page in it.
    if (!listed || listed.key !== key) return;
    const { page } = listed;
    setLoadingMore(true);
    const answer = await reviewCall({
      kind: "browse",
      filter: shownFilter,
      offset: page.rows.length,
      limit: PAGE,
    });
    setLoadingMore(false);
    if (answer?.kind !== "browse") return;
    const rows = [...page.rows, ...answer.page.rows];
    setListed((shown) =>
      shown === listed ? { key, page: { ...answer.page, rows } } : shown,
    );
  };
  const change = (patch: Partial<BrowseFilter>) =>
    setFilter((all) => ({ ...all, ...patch }));
  /** A filter's name, and how many subjects it would leave. */
  const counted = (name: string, count: number | undefined) => (
    <>
      {name} {count !== undefined && <span className="num">{count}</span>}
    </>
  );
  return (
    <div className="examPane">
      <SearchInput
        value={query}
        onChange={setQuery}
        placeholder={t("courseReviews.search")}
        aria-label={t("courseReviews.search")}
      />
      <FoldToggle
        open={filtersOpen}
        onToggle={() => setFiltersOpen(!filtersOpen)}
      >
        {t("common.filter")}
      </FoldToggle>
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
            value={filter.reviewed ? ["reviewed"] : []}
            onChange={(values) => change({ reviewed: values.length > 0 })}
          >
            <Chip value="reviewed">
              {counted(t("courseReviews.filter.reviewed"), page?.reviewed)}
            </Chip>
          </Chip.Group>
          <Chip.Group
            value={filter.tags}
            onChange={(values) => change({ tags: values as BrowseTag[] })}
          >
            {page?.tags.map(({ tag, count }) => (
              <Chip key={tag} value={tag}>
                {counted(t(`courseReviews.filter.${tag}`), count)}
              </Chip>
            ))}
          </Chip.Group>
        </div>
      )}
      <div className="scroll">
        {failed ? (
          <ErrorBanner onRetry={() => void load()}>
            {t("courseReviews.loadFailed")}
          </ErrorBanner>
        ) : !page ? (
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
                    row.people > 0 &&
                      t("courseReviews.people", { count: row.people }),
                    ...row.tags.map(tagLabel),
                    row.matchedTeachers.length > 0 &&
                      t("courseReviews.matchedTeachers", {
                        teachers: row.matchedTeachers.join(" / "),
                      }),
                    // Last: of many teachers the line loses the end.
                    row.teachers.join(" / "),
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                  onClick={() =>
                    open({ subject: row.subject, courseId: row.classId })
                  }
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
