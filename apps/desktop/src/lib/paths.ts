import type { Page, Section } from "./route-contract";

export const routePatterns = {
  home: "/home",
  timetable: "/timetable",
  lectures: "/lectures",
  course: "/lectures/:courseId",
  assignment: "/lectures/:courseId/assignments/:aid",
  web: "/web",
  tools: "/tools",
  pastExams: "/past-exams",
  exam: "/past-exams/exams/:examTerm/:examKey",
  pastExamCourse: "/past-exams/course/:examCourseId",
  settings: "/settings",
  section: "/settings/:section",
  about: "/about",
} as const;
const encode = encodeURIComponent;
export const paths = {
  home: () => routePatterns.home,
  timetable: () => routePatterns.timetable,
  exam: (key: string, term: string) =>
    `${routePatterns.pastExams}/exams/${encode(term)}/${encode(key)}`,
  lectures: (courseId?: string, assignmentId?: string) =>
    courseId
      ? `${routePatterns.lectures}/${encode(courseId)}${assignmentId ? `/assignments/${encode(assignmentId)}` : ""}`
      : routePatterns.lectures,
  web: () => routePatterns.web,
  tools: () => routePatterns.tools,
  pastExams: (courseId?: string) =>
    courseId
      ? `${routePatterns.pastExams}/course/${encode(courseId)}`
      : routePatterns.pastExams,
  settings: (section?: Section) =>
    section ? `${routePatterns.settings}/${section}` : routePatterns.settings,
  about: () => routePatterns.about,
  page: (page: Page) => paths[page](),
};
