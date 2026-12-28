import type { ComponentProps, RefObject } from "react";
import { ContextMenu, Tooltip } from "../../components/ui";
import { t } from "../../i18n";
import { ACTIVITIES, type Section } from "./useOutlineReading";
import "./outline-nav.scss";

/** The numbered lessons, down the outline's left edge. */
export function LessonRail({
  lessons,
  atIndex,
  current,
  due,
  actions,
  goLesson,
  rail,
}: {
  lessons: Section[];
  /** The lesson the course is at; those before it were held. */
  atIndex: number;
  current?: number;
  due: (lesson: Section) => boolean;
  actions: (lesson: Section) => ComponentProps<typeof ContextMenu>["actions"];
  goLesson: (id: number) => void;
  rail: RefObject<HTMLElement | null>;
}) {
  return (
    <nav className="lmsLessonRail" aria-label={t("lms.lessons")} ref={rail}>
      {lessons.map((l, index) => (
        // Which class a lesson was is set from its menu; Core
        // matches every class on its own (slotledger `3eb157`).
        <Tooltip key={l.id} label={l.title} side="right">
          <ContextMenu actions={actions(l)}>
            <button
              type="button"
              className={`${atIndex >= 0 && index <= atIndex ? "held" : ""}${l.id === current ? " current" : ""}${due(l) ? " due" : ""}`}
              aria-current={l.id === current ? "step" : undefined}
              onClick={() => goLesson(l.id)}
            >
              <span className="lmsRailLabel" data-label={l.label}>
                <span>{l.label}</span>
              </span>
            </button>
          </ContextMenu>
        </Tooltip>
      ))}
    </nav>
  );
}

/** The sections without a number and the course's activities. */
export function SectionTabs({
  sections,
  hasActivities,
  current,
  goLesson,
}: {
  sections: Section[];
  hasActivities: boolean;
  current?: number;
  goLesson: (id: number) => void;
}) {
  return (
    <nav className="lmsSectionTabs" aria-label={t("lms.lessons")}>
      {sections.map((section) => (
        <button
          type="button"
          key={section.id}
          className={`lmsSectionTab${current === section.id ? " current" : ""}`}
          aria-current={current === section.id ? "step" : undefined}
          title={section.title}
          onClick={() => goLesson(section.id)}
        >
          {section.title}
        </button>
      ))}
      {hasActivities && (
        <button
          type="button"
          className={`lmsSectionTab${current === ACTIVITIES ? " current" : ""}`}
          aria-current={current === ACTIVITIES ? "step" : undefined}
          onClick={() => goLesson(ACTIVITIES)}
        >
          {t("lms.activities")}
        </button>
      )}
    </nav>
  );
}
