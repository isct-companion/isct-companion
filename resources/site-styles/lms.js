/* LMS: small additions lms.css cannot make on its own. Core runs it after the
 * stylesheet on every LMS page. It adds elements and attributes and may move
 * a table into a box it adds; it never removes or hides the page's content. */

// The theme's accessibility widget measures every text as the page loads and
// writes the size back inline, also while the person has it at 100%. The
// text then no longer follows the window or a stylesheet, and on Android,
// where a measured size includes the app's text size, it grew by that again
// at every level of nesting. At 100% the sizes come off again.
const frozen = [...document.querySelectorAll("[data-asw-orgfontsize]")]
  .map((element) => ({
    element,
    measured: Number(element.dataset.aswOrgfontsize),
  }))
  .filter(
    ({ element, measured }) => parseFloat(element.style.fontSize) === measured,
  );
if (frozen.length) {
  const sizeOf = (element) => parseFloat(getComputedStyle(element).fontSize);
  const probe = document.createElement("span");
  probe.style.fontSize = "100px";
  document.body.append(probe);
  const textSize = sizeOf(probe) / 100;
  probe.remove();
  const looks = document.querySelectorAll(":root > style");
  for (const look of looks) look.disabled = true;
  for (const { element } of frozen) element.style.removeProperty("font-size");
  // The widget's own pass again, in its order (it drops the fraction): a size
  // the stylesheets do not give was written in the content, by a teacher.
  const written = frozen.filter(({ element, measured }) => {
    const own = Math.floor(sizeOf(element)) !== measured;
    element.style.fontSize = `${measured}px`;
    return own;
  });
  for (const { element } of frozen) {
    element.style.removeProperty("font-size");
    // Measured afresh, should the person use the widget.
    element.removeAttribute("data-asw-orgfontsize");
  }
  for (const { element, measured } of written)
    element.style.fontSize = `${Math.ceil(measured / textSize - 0.01)}px`;
  for (const look of looks) look.disabled = false;
}

// The notification preferences and report tables; the theme's
// .table-responsive and the timetable block already scroll.
boxWideTables("#region-main table:not(table table)");

// Dashboard timetable (block_tttimetable): mark today's weekday head,
// which lms.css draws as a filled pill, like the app's timetable. Only
// the day is marked: the period times are school data the script does
// not keep.
const days = [
  ["日", "Sun"],
  ["月", "Mon"],
  ["火", "Tue"],
  ["水", "Wed"],
  ["木", "Thu"],
  ["金", "Fri"],
  ["土", "Sat"],
][new Date().getDay()];
for (const table of document.querySelectorAll(".block_tttimetable table")) {
  const head = table.rows[0];
  if (!head) continue;
  const cell = [...head.cells].find((th) =>
    days.some((d) => th.textContent.trim().startsWith(d)),
  );
  if (cell) cell.dataset.isctToday = "";
}

// Long lists (grades, participants, submissions) narrow as the person types.
filterLongTables(
  "#region-main .isct-scroll > table, #region-main .no-overflow > table",
  ".isct-scroll, .no-overflow",
);

// Timetable: the year and quarter menus apply as they are picked. The 表示
// button beside them stays and does the same.
const term = document.querySelector(".block_tttimetable form.simplesearchform");
for (const menu of term?.querySelectorAll("select") ?? [])
  menu.addEventListener("change", () => term.requestSubmit());

// One menu instead of two: on a course's pages the site's links (the bar's
// menu button) go over the course's contents (a button of its own at the
// page's edge), and the menu button opens that drawer. The theme reads a
// button's target when it is pressed. Where the bar has room for the links,
// lms.css shows them there instead.
const siteLinks = document.querySelector(
  "#theme_remui-drawers-primary .drawercontent > .list-group",
);
const courseDrawer = document.getElementById("theme_remui-drawers-courseindex");
const menuButton = document.querySelector(
  ".navbar-toggler[data-target='theme_remui-drawers-primary']",
);
if (siteLinks && courseDrawer && menuButton) {
  siteLinks.classList.add("isct-site-nav");
  courseDrawer.querySelector(".drawercontent")?.prepend(siteLinks);
  menuButton.dataset.target = courseDrawer.id;
  document.documentElement.dataset.isctCourse = "";
}
// The theme fits the bar's links to its width when the window changes, and
// had measured them while it hid them.
window.dispatchEvent(new Event("resize"));

// Year / Q: thirteen links kept in a tree to unfold, a year and then a bare
// "1". The same links laid out as a table, a row for each year and a column
// for each quarter, so each is in sight. Only for a tree of years over
// quarters; any other the school may make keeps the theme's own menu.
const linkName = (link) => link.textContent.trim();
const quarter = /^[1-4]$/;
const openCategory =
  location.pathname.endsWith("/course/index.php") &&
  new URLSearchParams(location.search).get("categoryid");
for (const tree of document.querySelectorAll(
  ".catselector-menu + .dropdown-menu .category-wrapper, #drop-down-menu-catselector-menu .category-wrapper",
)) {
  const years = [...tree.children].flatMap((branch) => {
    const year = branch.querySelector(":scope > .menu-heading .category-link");
    const terms = [...branch.querySelectorAll(".menu-body .category-link")];
    return year ? [{ year, terms }] : [];
  });
  const columns = [
    ...new Set(years.flatMap(({ terms }) => terms.map(linkName))),
  ];
  if (
    !columns.some((term) => quarter.test(term)) ||
    !years.every(({ year }) => /^\d{4}$/.test(linkName(year))) ||
    tree.querySelector(".menu-body .menu-heading")
  )
    continue;
  const table = document.createElement("div");
  table.className = "isct-terms";
  table.style.setProperty("--terms", columns.length);
  const column = (term) => columns.indexOf(linkName(term));
  for (const { year, terms } of years) {
    year.classList.add("isct-term-year");
    table.append(year);
    for (const term of terms.sort((a, b) => column(a) - column(b))) {
      term.style.gridColumn = column(term) + 2;
      table.append(term);
    }
  }
  // What stood beside the years: every category.
  for (const link of tree.querySelectorAll(".category-link")) {
    link.classList.add("isct-term-all");
    table.append(link);
  }
  for (const link of table.children) {
    if (quarter.test(linkName(link))) link.textContent = `${linkName(link)}Q`;
    if (new URL(link.href).searchParams.get("categoryid") === openCategory)
      link.setAttribute("aria-current", "page");
  }
  tree.before(table);
  tree.hidden = true;
  // In the drawer the table is small enough to stand open under its name.
  const label = tree.closest(
    "#drop-down-menu-catselector-menu",
  )?.previousElementSibling;
  if (label) {
    label.dataset.isctOpen = "";
    label.tabIndex = -1;
  }
}

// The theme's footer draws its columns and their rules whether or not the
// school filled them in.
for (const part of document.querySelectorAll(
  "#page-footer :is(.footer-mainsection-wrapper, .footer-secondarysection-wrapper)",
))
  part.toggleAttribute(
    "data-isct-empty",
    !part.innerText.trim() &&
      ![...part.querySelectorAll("img")].some((img) => img.offsetWidth),
  );
