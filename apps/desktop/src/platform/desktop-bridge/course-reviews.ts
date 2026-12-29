import type {
  IdentityAction,
  IdentityAnswer,
  ReviewAction,
  ReviewAnswer,
} from "../../generated/persistence";

import type { BridgeCommands } from "./helpers";

export interface CourseReviewsBridge {
  /** The anonymous identity: its state, and enrolling, replacing or
   * deleting it. Enrol and Replace open Google's sign-in in the system
   * browser. */
  identity?(action: IdentityAction): Promise<IdentityAnswer>;
  courseReviews?(action: ReviewAction): Promise<ReviewAnswer>;
}

export function courseReviewsCommands({
  result,
}: BridgeCommands): CourseReviewsBridge {
  return {
    identity: (action) => result("identity", { action }),
    courseReviews: (action) => result("course_reviews", { action }),
  };
}
