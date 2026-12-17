/* TSUBAME: what tsubame.css cannot do on its own. Core runs it after the
 * stylesheet on every portal page. It moves the page's own blocks and adds
 * attributes; it never removes or hides content. */

// The job list and other wide tables get a box that scrolls sideways
// (Bootstrap's .table-responsive already does).
boxWideTables(".content-main table:not(table table)");

// The person's groups (所属グループ) go into the header, where the group at
// work is in sight on every page. A narrow header has no room: there they
// stay with the account facts in the menu.
const groups = document
  .getElementById("groupid")
  ?.closest("#accordionUserInfo > .accordion");
const title = document.querySelector("#head-nav .head-left-container");
if (groups && title) {
  const menu = groups.parentElement;
  const wide = matchMedia("(width >= 768px)");
  const place = () =>
    wide.matches ? title.after(groups) : menu.append(groups);
  place();
  wide.addEventListener("change", place);
}

// Pages about one group (its jobs, its detail) carry a menu that picks which
// (グループ選択). There the header's groups do that menu's work: they show the
// group picked, and a click picks another and stays on the page. On other
// pages each link opens its group's page, as the site has it. The page fills
// the list in after it loads, so the links are looked up when they are there.
const picker = document.querySelector(
  '.content-main select[name="selectedGroupId"]',
);
const list = groups?.querySelector("#groupid");
if (list && picker) {
  const groupOf = (a) => a.pathname.match(/\/(\d+)\//)?.[1];
  const mark = () => {
    for (const a of list.querySelectorAll("a[href]"))
      if (groupOf(a) === picker.value) a.setAttribute("aria-current", "page");
  };
  mark();
  new MutationObserver(mark).observe(list, { childList: true, subtree: true });
  list.addEventListener("click", (event) => {
    const a = event.target.closest("a[href]");
    const id = a && groupOf(a);
    if (![...picker.options].some((option) => option.value === id)) return;
    event.preventDefault();
    if (picker.value === id) return;
    picker.value = id;
    picker.dispatchEvent(new Event("change", { bubbles: true }));
  });
}

// The menu never marks the open page.
for (const a of document.querySelectorAll("#sidebarMenu .nav-link[href]"))
  if (
    a.origin === location.origin &&
    a.pathname === location.pathname.split(";")[0]
  )
    a.setAttribute("aria-current", "page");
