import { describe, expect, it } from "vitest";

import { english } from "@app/i18n";
import { submissionLabel } from "@app/lib/academic";
import { COURSE_FILE_POLICY } from "@app/lib/course-file-policy";
import { departmentById } from "@app/lib/departments";
import type { Assignment } from "@app/lib/model";
import { readRepoFile } from "@tests/harness";

/**
 * The parts of the course pipeline that decide what the finder may offer and
 * which department the study profile refers to.
 *
 * These modules had no suite of their own: the finder constants, the department
 * table, the generated course-file limits and the assignment state label were
 * only exercised through the panels that render them. The expectations below
 * come from the modules' contracts and the department table Core ships.
 *
 * `unit/` never mounts a component; everything here is plain node.
 */

/** The harness reads files but does not parse them, so this suite owns the cast. */
function repositoryJson<T>(path: string): T {
  return JSON.parse(readRepoFile(path)) as T;
}

/** The harness has no assignment builder; this suite owns one. */
function assignment(overrides: Partial<Assignment> = {}): Assignment {
  return {
    kind: "assignment",
    courseId: "2026-202602440",
    title: "Report 1",
    details: "",
    dueAt: null,
    source: { provider: "lms" },
    id: "assignment:1",
    rev: 1,
    updatedAt: "2026-10-01T00:00:00.000Z",
    updatedBy: "device:test",
    ...overrides,
  };
}

/** The real English catalogue: a key it lacks is a build error, not a label. */
const label = english;

/** The syllabus departments Core lists in the finder and study profile. */
const SYLLABUS_DEPARTMENTS = repositoryJson<
  {
    id: string;
    name: { ja?: string; en?: string };
    unitCode: string;
    scope: string;
  }[]
>("crates/app-core/src/course_query/departments.json");

describe("resolving the department stored in settings", () => {
  const cs = SYLLABUS_DEPARTMENTS.find((department) => department.id === "cs")!;

  it("resolves a subscription-scoped id by the part after the colon", () => {
    expect(departmentById(SYLLABUS_DEPARTMENTS, "2026:cs")).toBe(cs);
    expect(departmentById(SYLLABUS_DEPARTMENTS, "undergraduate:cs")).toBe(cs);
  });

  it("resolves every id the settings picker offers", () => {
    for (const department of SYLLABUS_DEPARTMENTS)
      expect(
        departmentById(SYLLABUS_DEPARTMENTS, department.id),
        department.id,
      ).toBe(department);
  });

  it("returns nothing when no department is selected", () => {
    expect(departmentById(SYLLABUS_DEPARTMENTS, undefined)).toBeUndefined();
    expect(departmentById(SYLLABUS_DEPARTMENTS, "")).toBeUndefined();
  });

  it("returns nothing for an id that names no department", () => {
    for (const value of ["astrophysics", "2026:csx", "xcs", "2026:"])
      expect(
        departmentById(SYLLABUS_DEPARTMENTS, value),
        value,
      ).toBeUndefined();
  });
});

describe("the course file limits the settings page edits", () => {
  it("keeps every limit a usable control with the default inside its range", () => {
    for (const [name, policy] of Object.entries(COURSE_FILE_POLICY)) {
      expect(Number.isInteger(policy.min), name).toBe(true);
      expect(Number.isInteger(policy.default), name).toBe(true);
      expect(Number.isInteger(policy.max), name).toBe(true);
      expect(policy.min, name).toBeGreaterThanOrEqual(1);
      expect(policy.default, name).toBeGreaterThanOrEqual(policy.min);
      expect(policy.default, name).toBeLessThanOrEqual(policy.max);
    }
  });
});

describe("the state label shown beside an assignment", () => {
  it("only appends a grade after Core marks the work as graded", () => {
    const graded = assignment({ grade: "秀" });
    expect(submissionLabel(graded, label, "graded")).toBe("graded 秀");
    expect(submissionLabel(graded, label, "submitted")).toBe("submitted");
    expect(submissionLabel(assignment(), label, "graded")).toBe("graded");
  });
});
