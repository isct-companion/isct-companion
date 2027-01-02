# Code quality: reuse and cohesion

What a change, and a code quality review, checks beyond "does it work".
[AGENTS.md](../AGENTS.md) states the project rules; this page spells out how
to apply them to design tokens, shared UI, where logic lives and how code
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
- Mantine comes first on the desktop (AGENTS.md §1). Pages import its
  components from `@mantine/core` directly; how they look and their defaults
  are set once, in `components/ui/theme.tsx`, as theme values and named
  variants. A wrapper in `components/ui` has to carry behaviour or put several
  parts together; one that only passes props on is a finding.
- Our own desktop UI is styled with CSS Modules in SCSS: one
  `<area>.module.scss` per feature area or shared component, its files as
  partials. Only `src/styles.scss` is global. Another area reaches an element
  through a prop or a `data-` attribute, never through its class, and two
  modules never rely on which of them loads last.
- The desktop writes a recurring part one way:
  - layout: `Group`, `Stack` and `SimpleGrid` with the theme's spacing keys; a
    pane's bar, foot and tool row are `Group`'s `bar`, `foot` and `tools`
    variants;
  - text: a hint is `Text size="sm" c="muted"`, a detail beside it `size="xs"`,
    a heading `Title`. A field's label, hint and error are the control's own
    `label`, `description` and `error`;
  - a row that opens something is `NavLink component="button"`; a course's row
    is `CourseRow`, a headed list `ListSection`, facts `DataList`;
  - a message in the page is `Notice` or `ErrorBanner`, nothing to show is
    `EmptyState`, a result or an undo is a toast;
  - a form's foot ends with the main button, Cancel before it in muted text,
    and what deletes or resets stands at its start.
- `yarn lint` checks both halves with Stylelint
  (`apps/desktop/stylelint.config.js`): raw colours, radii, type sizes, spacing
  and durations, and rules that find a control by its tag instead of a class
  or the theme. A value with no role stays only behind a `stylelint-disable`
  that says why.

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
  features (a large page, the bridge, `App.tsx`, `styles.scss`) is split along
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

## 5. Review checklist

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
10. Can someone who knows the product but not the language tell what a new main
    function does (§6)?
11. Data without its type past the edge, or the same arguments handed along in
    more than three files (§6)?
12. Does desktop code follow §7: data read where it is used, named actions, one
    order inside?
13. Does Rust follow §8: methods with their type, a table as its struct, unknown
    fields left alone?
14. Do the phones follow §9: three states for every read, named actions whose
    failure shows where it was asked for, and both shells changed alike?

A finding names the place, the rule above it breaks and the owner it should
move to.

## 6. How code reads, in every language

Someone who knows the product but not the language should get the gist of a
main function: what it does, in what order, and when it fails. These rules hold
for TypeScript, Rust, Swift and Kotlin; what only one language needs is in its
own section below.

### Flow

- **A main function reads top to bottom**: get the data, check it, work out
  the result, write it, answer. A blank line stands between the steps. Read
  late only what depends on an earlier step or costs a request.
- **It says what, its helpers say how.** Picking fields, converting and SQL go
  into named functions. A function whose name says no more than its one line
  stays where it was.
- **Leave early.** Guard clauses instead of nested branches.
- **Shape the data before the result.** Look up, filter and join into named
  values first; the returned object or the markup only puts them together.
- **A failure that only stops the function is passed on. One that changes the
  flow is a branch** with a name of its own (a refused password, a result
  nobody knows). None is swallowed or hidden behind a default value.

### Data

- **Data has its type from the edge in.** What a file, a database, a page or
  the network gives is parsed into its type where it enters. Nothing further in
  reads fields by name out of JSON.
- **Values with a meaning have named fields.** Three or more values that travel
  together, or several switches in a row, are a type, not a tuple or a list of
  arguments. A call shows what each value means.
- **A fixed set of values is an enum** (a union in TypeScript), and the value an
  outside source may add later has a case of its own.
- **The same arguments handed along together in more than three files are a type
  of their own,** with the functions that take them as its methods. It names a
  boundary the code already has.

### Names, files and comments

- **Names say what is done to what.** A free function is a verb and its object
  (`build_manual_course`, not `build`); a method can be short, since its type
  names the object. A yes or no starts with `is`, `has`, `can` or `should`.
- **One concept has one name, the same in every language.** `course_id` is never
  also the LMS's own number.
- **A file has one subject and is named for it.** No `utils`, `helpers` or
  `common`.
- **Comments say why,** in a sentence or two: a reason the code cannot show and
  someone would otherwise undo, such as a password that may be sent only once.
  What a line does is said by names. A rewrite keeps every reason it finds.

### Splitting

- **Split where a part has a name of its own**: a rule of the product, an
  algorithm that can be understood alone, a conversion that hides the flow, a
  step with its own way to fail.
- **Keep the simple in place**: an assignment, a two-line check, the same call
  written twice. §4 says when two pieces are one.
- **An abstraction needs a use that exists today.** That goes for a trait or
  protocol, a generic, a macro, a builder, and one more manager or provider.
- **Size is a reason to look, never a finding**: a function past about 60 lines,
  a file past about 300, more than five arguments, conditions more than two
  deep. A flat list of cases that each call one function is fine at any length.

A change applies this to new code and to the functions it rewrites anyway. A
rewrite of a whole module applies all of it, and changes no behaviour in the
same commit.

## 7. TypeScript: the desktop frontend

### Data

- **Data passes down one level at most.** A component gives its own child what
  the child shows. Anything needed two levels down, a callback included, is
  read where it is used, through a hook.
- **Where to read it:**
  - records most pages show: `useSharedRecords()`; settings: `useSettings()`;
  - what one page or section shows: `useScheduleQuery`, `useRecords`, or a
    `useQuery` on `deviceClient` for what the native side answers;
  - which editor, tab or panel is open across components: a zustand store in
    `stores/`;
  - opening another page: `useOpenPage()`, `useOpenSettings()`.
- **Reads go through the query cache.** No `useEffect` with a `useState` and an
  "is this still wanted" flag to load something. An effect is for what lies
  outside React: a listener, a timer, a window, the focus. Core's answers stay
  in the cache; zustand holds no copy of them.
- **Writes are named actions** in `stores/<area>-actions.ts`
  (`courseActions.removePlan(id, term)`). A component does not build an intent.
  One that nothing on the page waits for goes through `attempt` or
  `attemptUndoable`, which show the failure.
- **A component for one kind of record takes the record**
  (`<AssignmentCard assignment={…} />`). A component several kinds share takes
  the fields it shows (`<CourseRow title={…} meta={…} />`).
- **JSX only maps over rows, options or groups built before it.** It does not
  filter, sort, look up or join.

### Components

- **Logic moves to a hook when there is enough of it**: a read, several states
  and the actions that work on them go to `use-<name>.ts` beside the component,
  which returns named values and actions. A component with one or two states
  keeps them.
- **One order inside**: stores and context, queries, state, derived values,
  effects, actions, then the result. What a dependency needs earlier comes
  earlier.
- **A component is looked at from about 150 lines.** Do not cut one thought in
  two to meet the number.
- **Repeated rows are a list of data** and one `map`. Rows that differ in what
  they contain stay written out; a table that grows a flag for each row is
  worse (§4).
- **Fixed tables live outside the component**: options, icons by kind, label
  keys by status. A lookup replaces a chain of conditions on one value.
- **No conditional expression inside another** (ESLint checks).
- **Handlers have names** (`save`, `openCourse`). JSX refers to them, or calls
  one in a single line.
- **Props are a named `interface`** above the component
  (`interface CourseRowProps`). No `any`.

### Style

- Components and hooks are `function` declarations; helpers and handlers are
  arrow functions (`const showPeriod = (…) => …`). A generic, an overload, an
  assertion, or a helper used above its own definition stays a `function`.
- Imports come in three groups: packages, `@app` and `@repo`, then `./`.
- Layout is Prettier's (`apps/desktop/.prettierrc.json`); `yarn format` applies
  it.

## 8. Rust: Core and the native side

Ordinary Rust such as an iterator chain or `?` is no finding.

### Types and methods

- **What a record can tell or change from its own fields is its method**
  (`assignment.is_finished()`). Such methods stand in the crate that defines the
  type, spread over the modules whose subject they are; no trait is made only
  to add one from another crate. In `app-rules` the time is an argument.
- **Operations that share a transaction or another dependency are methods of one
  struct** that holds it (`courses.save(draft)`), split over files by subject.
  What it read before the write is called `before`, since it does not follow
  the write.
- **An algorithm over several objects stays a free function.** One function
  without state gets no struct.

### Stored records

- **A table is its struct**: one column per field, and no second copy as JSON. A
  column holds JSON only for a list or group that is always read and written
  with its row (a course's meetings), a downloaded file kept whole, or the value
  of a setting. The store parses that too: a caller gets `Vec<Meeting>`.
- **`serde_json::Value` stays with what has no fixed shape**: the units of the
  user document, copies in older formats, a school's payload before it is
  parsed.
- **An unknown field is ignored, never removed.** A write compares the struct
  before and after and puts only the changed fields into the user document, so
  what a later version stored survives an older one.
- **A new column raises the schema version,** and the user tables are generated
  from the document again; otherwise what the document already holds would not
  show. A new field inside a value that merges whole (`GROUPS` and the items of
  `LISTS` in `workspace/fields.rs`) gets a unit of its own, or raises the
  document's format.
- **A synced record this version cannot read stays in the document only.** Its
  table has no row for it, the log names the table, and an edit of it is an
  error, not a new record.
- **An enum lists every value ever stored.** Read them from the code that writes
  the field, older releases included; a type comment can miss one. A synced
  record holds it as `OrNewer<T>`, which keeps the name of a value that a newer
  version added: a record that cannot be read for it would be missing from the
  lists and backups, and be made a second time.
- **Tables are `STRICT`, and constraints only say what every merge keeps true**
  (`NOT NULL`, a key). A user table has no foreign key and no `CHECK` on an enum:
  two devices can merge into a record whose course is gone, or whose value is
  newer than this version. A child table is for items that are queried on their
  own or have their own id.

### Flow

- **`match` for states, `if` for a plain check, `let … else` to leave early.**
- **A chain is for one pass that reads in one go.** Several results, side
  effects or long conditions are a `for` loop. Building a value step by step
  with a local `mut` is fine.
- **Errors keep their type** up to the boundary that turns them into a code.
  No `.map_err(|error| error.to_string())` on the way.

### Style

- A file runs: the `//!` sentence that states its scope, imports, constants,
  types, what others call, then its own helpers. `mod.rs` declares modules and
  what they offer.
- Layout is `rustfmt`'s.

The shape, on the course editor:

```rust
impl CourseEditor<'_> {
    /// Saves what the person left in the form.
    fn save(&self, id: &str, draft: CourseDraft) -> Result<(), DataError> {
        let mut course = self.before.find_course(id)?;

        if !course.is_manual() {
            return self.save_overrides(&course, draft);
        }

        let on_timetable = draft.on_timetable;
        course.apply(draft);

        self.write.save(&course)?;
        self.set_on_timetable(&course, on_timetable)
    }
}
```

## 9. Swift and Kotlin: the phones

iOS and Android do the same things, each in its platform's own way. Compare what
a page does, never line by line: controls, gestures and navigation are the
platform's. A feature has the same folder name on both, split along the same
parts.

### Data

- **Every read of Core has three states: loading, a value, failed.** A screen
  reads through the one helper (`CoreRead`), which
  - keeps the last value while it reads again, and after a read that failed;
  - drops an answer that comes after the screen asked for something else;
  - reads again when Core says that what was read changed.
- **A failed read shows as failed, with Retry.** It is never an empty list, a
  skeleton that stays, or "not found". A model's read method throws; it does not
  answer `nil`/`null` for a failure. `nil` is Core's own answer that there is no
  such record.
- **Writes are named actions of the model** (`model.assignments.hide(item)`),
  one object per subject. A view builds no `WorkspaceIntent`, `Preference` or
  `ExamAction`, and never touches the session.
- **A write's failure shows where it was asked for**: a form keeps what was
  entered and says why under it; anything else shows it as the app's feedback
  over whichever page is open. A conflict is a failure like any other.
- **A write runs in the model's scope,** with everything that follows it, such as
  its Undo. Leaving the page stops neither.
- **Data passes down one level at most.** What is needed deeper is read where it
  is used: `@Environment` in SwiftUI, a `CompositionLocal` in Compose.
- **States that change together have one holder**: an `@Observable` class, or a
  `@Stable` class from `rememberX()`. One or two stay in the view.
- **A form is one value of Core's.** The view holds the form and sends each
  change to Core, which answers the next form and whether it can be saved.

### Views

- **The tree only places named values.** Filter, join and choose the words
  before it.
- **A part with a name is a view of its own** (`CourseHeader`, `LessonChips`),
  not a stretch of a long body or a computed property that returns a view with
  logic in it.
- **Compare the SDK's enum cases, not strings.** Where Core still sends a
  string, one extension beside the type gives it its meaning.
- **An effect's key names everything it reads** (`.task(id:)`,
  `LaunchedEffect(…)`). A catch around a suspension lets a cancellation through.

### Swift

- A read belongs to the view's `.task(id:)`, a write to a `Task` the model
  starts.
- `AppModel` owns the session. A subject is an `@Observable` class of its own in
  `Core/`, reached through it.

### Kotlin

- Routes are `@Serializable` types. No route string, no argument read by name.
- `modifier` is a composable's first optional argument, and goes to its
  outermost element.
- What the person typed or chose is `rememberSaveable`. A secret never is.
- No `runCatching` around a suspending call: it swallows the cancellation.
