import { EyeOff, Flag, MoreHorizontal } from "lucide-react";
import { Button, Menu, Text } from "../../components/ui";
import { notify } from "../../components/notifications/notify";
import { t } from "../../i18n";
import type {
  PeriodText,
  ReportReason,
  ReviewText,
  ReviewTexts,
} from "../../generated/persistence";
import { reasonLabel, reviewCall } from "./reviews";

const REPORT_REASONS: ReportReason[] = [
  "attack",
  "vulgar",
  "discrimination",
  "privacy",
  "off-topic",
  "exam-answers",
  "advertising",
];

/** The comments of the teacher and years shown. Reading a subject's comments
 * takes one of the day's reads, so they wait for Show. */
export function Comments({
  shown,
  texts,
  loading,
  show,
  hide,
}: {
  shown: PeriodText[];
  /** The subject's comments, once read. */
  texts?: ReviewTexts;
  loading: boolean;
  show: () => void;
  hide: (id: string) => void;
}) {
  const comments = shown.flatMap(({ id, year }) => {
    const text = texts?.texts.find((text) => text.id === id);
    return text ? [{ text, year }] : [];
  });
  return (
    <section className="reviewComments">
      <div className="reviewCommentsHead">
        <h3>
          {t("courseReviews.texts")}{" "}
          <span className="num">{texts ? comments.length : shown.length}</span>
        </h3>
        {!texts && shown.length > 0 && (
          <Button
            variant="light"
            size="compact-sm"
            loading={loading}
            onClick={show}
          >
            {t("courseReviews.showTexts")}
          </Button>
        )}
        {texts && texts.readsLeft !== null && (
          <Text size="xs" c="dimmed">
            {t("courseReviews.readsLeft", { count: texts.readsLeft })}
          </Text>
        )}
      </div>
      {comments.length > 0 && (
        <ul className="reviewTexts">
          {comments.map(({ text, year }) => (
            <Comment key={text.id} text={text} year={year} hide={hide} />
          ))}
        </ul>
      )}
    </section>
  );
}

/** One comment with its year, and Report and Hide in its menu. */
function Comment({
  text,
  year,
  hide,
}: {
  text: ReviewText;
  year: number | null;
  hide: (id: string) => void;
}) {
  return (
    <li>
      <p lang={text.lang}>{text.body}</p>
      {year !== null && <small className="num">{year}</small>}
      <Menu position="bottom-end">
        <Menu.Target>
          <Button
            variant="subtle"
            size="compact-sm"
            color="gray"
            aria-label={t("examShare.more")}
          >
            <MoreHorizontal size={16} />
          </Button>
        </Menu.Target>
        <Menu.Dropdown>
          <Menu.Item
            leftSection={<EyeOff size={14} strokeWidth={1.75} aria-hidden />}
            onClick={() => hide(text.id)}
          >
            {t("courseReviews.hide")}
          </Menu.Item>
          <Menu.Sub
            label={t("courseReviews.report")}
            leftSection={<Flag size={14} strokeWidth={1.75} aria-hidden />}
          >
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
          </Menu.Sub>
        </Menu.Dropdown>
      </Menu>
    </li>
  );
}
