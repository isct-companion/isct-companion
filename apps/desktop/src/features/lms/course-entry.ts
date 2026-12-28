/** How a course is opened on Lecture Desk: from which class or assignment. */
export type CourseEntry = {
  /** Null opens the all-quarter archive. Omitted uses the course’s own quarter. */
  term?: string | null;
  courseId: string;
  request: number;
  date?: string;
  startTime?: string;
  endTime?: string;
  assignmentId?: string;
};
