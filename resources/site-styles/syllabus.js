/* Science Tokyo syllabus. Core runs it after the stylesheet. It moves the
 * page's own search into its header and adds a field and attributes; it never
 * removes content. */

// The English pages also call themselves Japanese; the header's language link
// knows which one this is.
if (document.querySelector(".l-header__sub-nav a.is-current[href*='hl=en']"))
  document.documentElement.lang = "en";

// Header, search and place were three bars; the search joins the header. Its
// form, and the words that say what it searches, stay the page's.
const headerRow = document.querySelector(".l-header__primary");
const siteSearch = document.querySelector(".c-search-band .c-search");
if (headerRow && siteSearch)
  headerRow.querySelector(".l-header__logo")?.after(siteSearch);

// A department's courses, or the results of a search: a field above them
// narrows them as the person types (a name, a teacher, 3Q). The tabs over a
// department's list fetch their rows when pointed at, so the rows are read when
// needed, and the field holds over every tab.
const courseList =
  document.querySelector(".c-tab__body") ??
  document.querySelector(".is-table-wrap-fixed");
if (courseList) {
  const shown = () =>
    [...courseList.querySelectorAll("tbody tr")].filter(
      (row) => !row.closest("[inert]"),
    );
  // On a phone a course is lines without a head; its date carries the name.
  const nameDates = () => {
    for (const table of courseList.querySelectorAll("table")) {
      const head = table.tHead?.rows[0]?.cells;
      if (!head) continue;
      const name = head[head.length - 1].textContent
        .replace(/\s+/g, " ")
        .trim();
      for (const row of table.tBodies[0]?.rows ?? [])
        if (
          row.cells.length === head.length &&
          row.lastElementChild.textContent.trim()
        )
          row.lastElementChild.dataset.isctHead = name;
    }
  };
  // The heads break a line where the words need a space once on one line.
  for (const br of courseList.querySelectorAll("thead br")) br.before(" ");
  nameDates();
  const narrow = shown().length >= 20 && addFilter(courseList, shown);
  document.body.addEventListener("htmx:afterSwap", () => {
    nameDates();
    if (narrow) narrow();
  });
  if (narrow)
    courseList.parentElement.addEventListener("click", (event) => {
      if (event.target.closest("[data-tab-button]")) narrow();
    });
}
