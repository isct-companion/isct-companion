import { useEffect, useState } from "react";
import { Button, Menu, Text } from "../../components/ui";
import { notify } from "../../components/notifications/notify";
import { t } from "../../i18n";
import type {
  ReportReason,
  ReviewText,
  ReviewTexts,
  SubjectReviews,
} from "../../generated/persistence";
import { NeedIdentity } from "./NeedIdentity";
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

/** The comments: a count and Show; the first look of the day at a subject
 * counts against the day's reads, so that is said before. */
export function Texts({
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

/** One anonymous comment, with Report and Hide. */
function TextItem({ text, hidden }: { text: ReviewText; hidden: () => void }) {
  return (
    <li className="reviewText">
      <div className="reviewTextHead">
        <b>{t("courseReviews.anonymous")}</b>
        <span className="titleRowSpacer" />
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
      <p lang={text.lang}>{text.body}</p>
    </li>
  );
}
