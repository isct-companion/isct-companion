/* 教務Web: small DOM additions kyomu.css cannot make on its own. Core runs it
 * after the stylesheet on every page and popup. It adds elements and
 * attributes and may move the page's own blocks into them; it never removes
 * or hides content, and moved elements keep their ids and handlers. */

// App bar: the phone layout's account and links (.userStatus_SP) are a
// second band under the header; move them into the bar as its last
// item, so the stylesheet lays them out as part of one bar.
const bar = document.getElementById("ctl00_divHeader");
const phoneBar = document.querySelector(".userStatus_SP");
if (bar && phoneBar && phoneBar.parentElement !== bar) bar.append(phoneBar);

// Logo. The narrow layout's logo opened the menu, as the button beside it
// does; it goes to the top page instead, as the wide layout's does, by moving
// into the site's own link there.
const home = document.getElementById("ctl00_lnkTop");
const logo = document.querySelector(".divHeader .imgTop2");
if (home && logo) {
  logo.removeAttribute("onclick");
  home.append(logo);
}

// Menu button: opens and closes the menu under the bar. Where the side menu
// has its column (a wide window) the site's button opened the phone menu, the
// same links again, over it; there it folds that column away, or back, and the
// choice holds for the next pages. It is a submit button in the page's form,
// so a click the site's own handler missed sent the form; now it is not.
const root = document.documentElement;
const trigger = document.querySelector(".divHeader .menu-trigger");
const phoneMenu = document.getElementById("modal-menu");
// The phone menu repeats the side menu's links without its class, which the
// stylesheet and the current-page mark below go by.
phoneMenu?.querySelector(".modal-body")?.classList.add("sideMenu");
if (localStorage.getItem("isct-menu") === "closed")
  root.dataset.isctMenu = "closed";
if (trigger) {
  trigger.type = "button";
  trigger.addEventListener(
    "click",
    (event) => {
      if (matchMedia("(width > 1200px)").matches) {
        event.stopImmediatePropagation();
        const fold = root.dataset.isctMenu !== "closed";
        root.dataset.isctMenu = fold ? "closed" : "open";
        localStorage.setItem("isct-menu", root.dataset.isctMenu);
      } else if (phoneMenu?.classList.contains("in")) {
        event.stopImmediatePropagation();
        // The dialog closes on a click beside its content.
        phoneMenu.click();
      }
    },
    true,
  );
}

// Side menu (and the phone menu, which repeats it): the site never
// marks the open page. Mark the link to this page as current; when a
// parent item and its sub-item both point here (申告科目の参照 and
// 時間割から), the last one is the page and the earlier ones its
// section. The folder address serves Default.aspx, which the menu links
// to by name (学生トップ).
const page = (url) =>
  decodeURI(url.pathname).toLowerCase().replace(/\/$/, "/default.aspx");
const here = page(location);
const groups = new Map();
for (const a of document.querySelectorAll(".sideMenu a[href]")) {
  const url = new URL(a.getAttribute("href"), location.href);
  if (url.origin !== location.origin || page(url) !== here) continue;
  const menu = a.closest(".sideMenu");
  if (!groups.has(menu)) groups.set(menu, []);
  groups.get(menu).push(a);
}
for (const links of groups.values()) {
  links.pop().setAttribute("aria-current", "page");
  for (const a of links) a.dataset.isctCurrent = "section";
}

// 学生トップ notices: each link starts with its date ("2026/11/04 …").
// Put the date and the title in spans of their own so the list can set
// dates in a column. The text, the link and its popup handler stay.
const splitNews = () => {
  for (const a of document.querySelectorAll("#divOsirase .newsItem > a")) {
    if (a.querySelector(".isct-news-date")) continue;
    const first = a.firstChild;
    const m =
      first?.nodeType === Node.TEXT_NODE &&
      first.textContent.match(/^\s*(\d{4}\/\d{1,2}\/\d{1,2})\s*/);
    if (!m) continue;
    first.textContent = first.textContent.slice(m[0].length);
    const date = document.createElement("span");
    date.className = "isct-news-date";
    date.textContent = m[1];
    const title = document.createElement("span");
    title.className = "isct-news-title";
    title.append(...a.childNodes);
    a.append(date, title);
  }
};
const news = document.getElementById("divOsirase");
if (news) {
  splitNews();
  new MutationObserver(splitNews).observe(news, {
    childList: true,
    subtree: true,
  });
}

// Wide tables. The registration grid is left out: its day heads stick
// under the bar, which needs the page to be the scroller.
boxWideTables(".mainContents table:not(table table, #timetable)", {
  always: true,
});

// Sections as cards. The site has no section element; a section is a
// heading (h3) and what follows it. What a page holds differs from
// student to student, so cards follow structure, never names: every h3
// in the content root (.mainContents, which both master pages use)
// starts a card, in place. Headings inside a dialog or a table are not
// sections.
//  - A block that opens with its only heading (style, script and
//    hidden elements such as print-only headers aside) is itself the
//    card.
//  - Otherwise the heading and the siblings after it, up to the next
//    heading or a block that holds one, are wrapped in a new card.
for (const heading of document.querySelectorAll(".mainContents h3")) {
  if (heading.closest(".isct-card, .modal, table")) continue;
  const block = heading.parentElement;
  const opens = [...block.children].find(
    (e) =>
      !["SCRIPT", "STYLE", "BR"].includes(e.tagName) &&
      getComputedStyle(e).display !== "none",
  );
  if (
    !block.matches(".mainContents") &&
    opens === heading &&
    block.querySelectorAll("h3").length === 1
  ) {
    block.classList.add("isct-card");
    continue;
  }
  const group = [heading];
  for (
    let n = heading.nextElementSibling;
    n && n.tagName !== "H3" && !n.querySelector("h3");
    n = n.nextElementSibling
  )
    group.push(n);
  const card = document.createElement("div");
  card.className = "isct-card";
  heading.before(card);
  card.append(...group);
}

// Long lists (grades, course lists) narrow as the person types.
filterLongTables(".mainContents .isct-scroll > table", ".isct-card");

// Zeros in tables (no credits in a category): marked by their value
// alone, so any table, any student; the stylesheet quiets them so the
// categories that hold credits stand out.
for (const cell of document.querySelectorAll(".mainContents td")) {
  if (cell.querySelector("a, input, button, select, img")) continue;
  if (/^0(\.0+)?$/.test(cell.textContent.trim())) cell.dataset.isctZero = "";
}

// Registration pages: the course search button and the quarter view
// (表示クォーター) sit on two rows; put the quarter view into the
// button row, after the search, so the grid's controls are one
// toolbar. Moving keeps the radios and their postbacks.
const quarters = document.querySelector(".rdoQ")?.parentElement;
const search = document.querySelector(".divSearchKamoku");
if (quarters && search && search.nextElementSibling !== quarters)
  search.after(quarters);
