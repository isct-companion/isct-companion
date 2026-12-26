import { ThumbsDown, ThumbsUp } from "lucide-react";
import { tagLabel } from "./reviews";

/** Recommend or not as a thumb, named when pointed at. */
export function ReviewThumb({ tag }: { tag: string }) {
  const Icon = tag === "all.recommend" ? ThumbsUp : ThumbsDown;
  return (
    <span className="reviewThumb" title={tagLabel(tag)}>
      <Icon size={14} strokeWidth={1.75} aria-hidden />
    </span>
  );
}
