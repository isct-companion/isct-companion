# Code quality: reuse and cohesion

What a change, and a code quality review, checks beyond "does it work".
[AGENTS.md](../AGENTS.md) states the project rules; this page spells out how
to apply them to design tokens, shared UI, where logic lives and how Rust
reads.

## 1. Design tokens

Tokens are defined once in [`design/tokens`](../design/README.md) (W3C
[Design Tokens Format 2025.10](https://www.w3.org/community/reports/design-tokens/CG-FINAL-format-20251028/))
and generated for desktop CSS, Swift, Kotlin and Core. Edit the token files,
never the generated outputs.

- **Components use role tokens, not raw values.** Colour, radius, spacing,
  font size, shadow and motion come from a token (`var(--accent)`,
  `var(--radius-control)`, `calc(var(--type-row-size) * var(--text))`). A raw
  hex, `rgb()`, `px` radius or font size in component CSS, `style={{}}`,
  SwiftUI or Compose code is a finding.
- **Allowed raw values:** `0`, `50%` and `999px` for a circle or pill,
  `1px` hairlines, `inherit` / `currentColor`, and values that are geometry
  rather than style (an icon's viewBox, a measured layout size).
- **No feature-local token sets that restate global roles.** A
  `--lms-radius-sm` that means the same as `--radius-control` is replaced by
  the global token. A feature may keep a local custom property only for a
  value that exists nowhere else, and it is derived from global tokens
  (`--row-hover: color-mix(in srgb, var(--accent) 8%, transparent)`), not
  from literals.
- **A new role goes into `design/tokens`, for every platform.** If a value is
  needed and no token fits, add a role token with a `$description`, rebuild
  with `yarn design:tokens`, and use it on all shells. Do not add a second
  name for an existing role, and do not add a token for a one-off.
- **Spacing and sizes follow the scale.** Use the spacing and workspace
  tokens; a new value between two steps of the scale is a finding unless it
  is justified in a comment.
- **Dark mode and themes come from the token files.** A component never
  branches on the theme to pick a colour.

## 2. Shared UI

- One implementation per UI pattern (chip, button, card, empty state,
  confirm dialog, form row). Before writing markup and CSS for one, look in
  `apps/desktop/src/components/ui`; extend the existing component rather
  than restyling a copy.
- Radix and the other existing libraries come first (AGENTS.md §1).

## 3. Where logic lives

The project rules already decide most of this: domain decisions in Core
(AGENTS.md §4), one interface for shared behaviour (§2), native differences at
compile time (§3). Review for the two smells that break them
([Fowler's change preventers](https://refactoring.guru/smells/shotgun-surgery)):

- **Shotgun surgery — one concept, many places.** Changing one rule
  (a deadline, a status, a validation, a label mapping) needs edits in
  several files, or in desktop and iOS and Android. Move it to one owner,
  usually Core, and let the others call it.
- **Divergent change — one file, many reasons.** A file edited for unrelated
  features (a large page, the bridge, `App.tsx`, `styles.css`) is split along
  the reasons it changes, so each part has one owner.
- **Shells do not decide.** TypeScript, Swift and Kotlin that compute what is
  due, what is valid or what to show next duplicate Core. Move the decision
  to the owning Core crate and render its result. Put pure rules and read
  models in `app-rules`, scheduled work in `app-jobs`, and intent handling in
  `app-core`. See [where Core code goes](development.md#where-core-code-goes).
- **Repeated boundary code goes through one helper.** For example, every
  bridge command validates its native result the same way, through a shared
  validator, not a hand-written check per command.

## 4. When not to merge duplicates

Prefer duplication over the wrong abstraction
([AHA](https://kentcdodds.com/blog/aha-programming)). Merge two pieces of code
only when they are the same concept and must change together, not because
they look alike. Two copies that would diverge on the next product change
stay separate. An abstraction that grows flags and special cases for each
caller is a finding too; inline it back.

## 5. How Rust reads

Someone who does not know Rust should get the gist of a main function: what
it does and in what order. The gist is enough. Ordinary Rust such as an
iterator chain or `?` is no finding, and neither is length alone.

- **Write the happy path first.** Get the data, decide, then write the
  result, with a blank line between the three. A failure that only stops the
  function is a `?`. A failure that changes the flow (a refused password, a
  result nobody knows) is a branch: plan it from the start and give it a name.
  Read late only what depends on an earlier step or costs a request.
- **A main function says what, its helpers say how.** Building JSON, picking
  fields and SQL go into named functions, one per kind of record. Do not
  split off a function whose name says no more than its one line.
- **Names say what is done to what.** A free function is a verb and its
  object (`build_manual_course`, not `build`); a method can be short, since
  its type names the object. A function that answers yes or no starts with
  `is_`, `has_` or `can_`. One concept has one name: `course_id` is never
  also the LMS's own number.
- **At most one comment line on a function,** and none where the name says
  it. None inside the flow. The exception is one line for a reason the code
  cannot show and someone would otherwise undo, such as a password that may
  be sent only once. The opening `//!` sentence of a module stays.
- **JSON stays at the edges.** Rules read rows as their types, and a fixed
  set of values is an enum. Merging, and writing back to a stored row, keep
  the raw JSON so unknown fields survive.

The shape, on a function that saves a course the person edited:

```rust
/// Saves what the course editor left.
fn save_course(…) -> Result<(), DataError> {
    let term = Term::parse(term_id)?;
    let existing = find_edited_course(current, editing)?;

    let course = build_manual_course(existing, draft, &term);

    save_manual_course(write, &course)?;
    place_on_timetable(write, &course, draft.on_timetable)
}
```

Apply this to new code and to functions a change already rewrites; do not
rename or restyle the rest for its own sake.

## 6. Review checklist

1. Raw colour, radius, spacing or font size outside `design/tokens`?
2. A feature-local token or component that restates a global one?
3. The same rule implemented in more than one file or shell?
4. A shell making a decision Core should own?
5. A file that changes for unrelated reasons?
6. Unused files, exports or dependencies left behind?
7. Is each merge of duplicates the same concept (§4)?
8. A UI change made in one shell only, without a decision that keeps the
   feature there (AGENTS.md §2)?

9. Does a default build register a listener, retain state, run a script or
   format a log only for developer tooling? Trace both ends of the boundary,
   including the frontend build and native callbacks.
10. Can a reader who does not know Rust tell what a new main function does (§5)?

A finding names the place, the rule above it breaks and the owner it should
move to.
