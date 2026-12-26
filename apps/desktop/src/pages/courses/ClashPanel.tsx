import { Button, ErrorBanner, Tag, UiButton } from "../../components/ui";
import { t } from "../../i18n";
import type {
  ClashGroup,
  ClashMember,
  PlanMove,
} from "../../generated/persistence";
import { DAYS } from "../../lib/course-query";
import { termQuarter, termYear } from "../../lib/academic";
import type { TermId } from "../../lib/model";
import { DraftMoves, PlanningPanel } from "./CoursePanel";
import { useYearChoices, type PlanActions } from "./usePlan";

function Member({
  member,
  move,
  plan,
  readOnly,
  open,
}: {
  member: ClashMember;
  move?: PlanMove;
  plan: PlanActions;
  readOnly: boolean;
  open?: () => void;
}) {
  const { courseId, draftTerm, title } = member;
  return (
    <li>
      <div className="clashMember">
        {open ? (
          <UiButton type="button" className="textButton" onClick={open}>
            {title}
          </UiButton>
        ) : (
          <b>{title}</b>
        )}
        <small>{member.code}</small>
        {member.recommended?.mark === "required" && (
          <Tag tone="warn">{t("courses.finder.condition.required")}</Tag>
        )}
      </div>
      {member.courseId && !member.draftTerm && (
        <small>{t("courses.clashGroups.fixed")}</small>
      )}
      {!readOnly && courseId && draftTerm && (
        <div className="clashActions">
          {move && (
            <DraftMoves
              move={move}
              busy={plan.busy}
              changeClass={(course) =>
                plan.changeClass(courseId, title, course, move.draftTerm)
              }
              moveTo={(to) => plan.moveTo(courseId, title, move, to)}
            />
          )}
          <Button
            size="xs"
            variant="light"
            color="red"
            disabled={plan.busy}
            onClick={() => plan.remove(courseId, draftTerm)}
          >
            {t("common.remove")}
          </Button>
        </div>
      )}
    </li>
  );
}

const titleOf = (group: ClashGroup, courseId: string) =>
  group.members.find((member) => member.courseId === courseId)?.title ?? "";

/** Every clash of the year on screen, each with its ways out. */
export function ClashPanel({
  term,
  readOnly,
  plan,
  close,
  openCourse,
}: {
  term: TermId;
  readOnly: boolean;
  plan: PlanActions;
  close: () => void;
  openCourse: (courseId: string) => void;
}) {
  const query = useYearChoices(term);
  const groups = query.value?.groups;
  const moves = query.value?.moves;
  return (
    <PlanningPanel
      title={t("courses.clashGroups.title", { year: termYear(term) })}
      subtitle={
        groups ? t("courses.clashGroups.count", { count: groups.length }) : ""
      }
      close={close}
    >
      {query.error && (
        <ErrorBanner onRetry={query.retry}>{query.error}</ErrorBanner>
      )}
      {groups && !groups.length && <p>{t("courses.clashGroups.none")}</p>}
      {groups?.map((group) => {
        const onScreen = group.slots.some((slot) => slot.termId === term);
        return (
          <section
            key={`${group.slots[0]!.termId}:${group.members.map((member) => member.courseId ?? member.title).join(":")}`}
            className="clashGroup"
          >
            <div className="clashSlots">
              {group.slots.map((slot) => (
                <Tag
                  key={`${slot.termId}-${slot.day}-${slot.startTime}`}
                  tone="danger"
                >
                  {termQuarter(slot.termId)} {DAYS[slot.day - 1]}{" "}
                  {slot.startTime}–{slot.endTime}
                </Tag>
              ))}
            </div>
            {group.inseparable.map(([first, second]) => (
              <p key={`${first}:${second}`} className="clashInseparable">
                {t("courses.clashGroups.inseparable", {
                  first: titleOf(group, first),
                  second: titleOf(group, second),
                })}
              </p>
            ))}
            <ul>
              {group.members.map((member) => (
                <Member
                  key={member.courseId ?? member.title}
                  member={member}
                  move={member.courseId ? moves?.[member.courseId] : undefined}
                  plan={plan}
                  readOnly={readOnly}
                  open={
                    onScreen && member.courseId
                      ? () => openCourse(member.courseId!)
                      : undefined
                  }
                />
              ))}
            </ul>
          </section>
        );
      })}
    </PlanningPanel>
  );
}
