import { Refusal } from "../../shared/bytes.ts";
import type { Env } from "./env.ts";

/** Subjects and the teachers who taught them, from the project's public
 * Isct-Data files. A review names a teacher only as these do, so the name
 * needs no reading by a person. */
const INDEX = "https://data.isctcomp.app/index.json";
const STORED = "catalog.json";

interface Names {
  ja: string;
  en?: string;
}
export interface Subject extends Names {
  teachers: string[];
  mergedInto?: string;
}
export interface Catalog {
  /** The index entries this copy was read from. */
  source: string;
  subjects: Record<string, Subject>;
}

interface Index {
  subjects: Record<string, { source: string; hash: string }>;
  academicYears: Record<
    string,
    { courses?: { source: string; hash: string }[] }
  >;
}
interface Registry {
  subjects: { id: string; codes: string[]; mergedInto?: string }[];
}
interface Courses {
  offerings: { code: string; title: Names; instructors: Names[] }[];
}

/** The subject codes a printed code names, its class section aside: one, or
 * two for `ENT.G602(LAW.X602)`. The app reads codes by the same rule
 * (`printed_codes` in `crates/app-rules/src/school/subjects.rs`). */
const printedCodes = (code: string): string[] =>
  code.replace(/-\d+$/, "").split(/[()]/).filter(Boolean);

export async function catalog(env: Env): Promise<Catalog> {
  const stored = await env.BUCKET.get(STORED);
  if (!stored) throw new Refusal(503, "unavailable");
  return stored.json<Catalog>();
}

/** Reads the published files again when one changed. Names and teachers of
 * earlier years stay: their reviews still name them. */
export async function refreshCatalog(env: Env): Promise<void> {
  const index = await read<Index>(INDEX);
  const registry = index.subjects["1"];
  if (!registry) throw new Error("The index names no subject registry.");
  const files = Object.keys(index.academicYears)
    .sort()
    .flatMap((year) => index.academicYears[year]?.courses ?? []);
  const source = JSON.stringify([registry, ...files].map((file) => file.hash));
  const stored = await env.BUCKET.get(STORED);
  const before = stored ? await stored.json<Catalog>() : undefined;
  if (before?.source === source) return;

  const subjects: Catalog["subjects"] = {};
  const subjectOf = new Map<string, string>();
  for (const { id, codes, mergedInto } of (
    await read<Registry>(new URL(registry.source, INDEX))
  ).subjects) {
    const known = before?.subjects[id];
    subjects[id] = {
      ja: known?.ja ?? codes[0] ?? id,
      en: known?.en,
      teachers: known?.teachers ?? [],
      mergedInto,
    };
    for (const code of codes) subjectOf.set(code, id);
  }
  for (const file of files) {
    const courses = await read<Courses>(new URL(file.source, INDEX));
    for (const { code, title, instructors } of courses.offerings) {
      const id = printedCodes(code).map((part) => subjectOf.get(part)).find(Boolean);
      const subject = subjects[id ?? ""];
      if (!subject) continue;
      subject.ja = title.ja;
      subject.en = title.en;
      for (const { ja } of instructors) {
        if (ja && !subject.teachers.includes(ja)) subject.teachers.push(ja);
      }
    }
  }
  await env.BUCKET.put(STORED, JSON.stringify({ source, subjects }));
}

async function read<T>(url: string | URL): Promise<T> {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url} answered ${response.status}.`);
  return response.json<T>();
}
