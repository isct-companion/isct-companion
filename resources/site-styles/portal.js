/* Portal customization script: small DOM additions the stylesheets cannot
 * make on their own. Core runs it after the CSS on every page of the
 * "portal" sites, so each section checks the page's site first. It adds
 * elements and attributes and may move the page's own blocks into them; it
 * never removes or hides content, and moved elements keep their ids and
 * handlers. */
(() => {
  const site = document.documentElement.dataset.isctSite;

  // TSUBAME: some tables (the job list) are wider than the window and sat
  // straight in the content, widening the page. Each outermost table gets
  // a box of its own that scrolls sideways, unless its parent already
  // scrolls (Bootstrap's .table-responsive).
  if (site === "tsubame") {
    for (const table of document.querySelectorAll(".content-main table:not(table table)")) {
      const parent = table.parentElement;
      if (parent.classList.contains("isct-scroll") || /auto|scroll/.test(getComputedStyle(parent).overflowX)) continue;
      const box = document.createElement("div");
      box.className = "isct-scroll";
      table.before(box);
      box.append(table);
    }
  }

  if (site === "kyomu") {
    // App bar: the phone layout's account and links (.userStatus_SP) are a
    // second band under the header; move them into the bar as its last
    // item, so the stylesheet lays them out as part of one bar.
    const bar = document.getElementById("ctl00_divHeader");
    const phoneBar = document.querySelector(".userStatus_SP");
    if (bar && phoneBar && phoneBar.parentElement !== bar) bar.append(phoneBar);

    // Side menu (and the phone menu, which repeats it): the site never
    // marks the open page. Mark the link to this page as current; when a
    // parent item and its sub-item both point here (申告科目の参照 and
    // 時間割から), the last one is the page and the earlier ones its
    // section. The folder address serves Default.aspx, which the menu links
    // to by name (学生トップ).
    const page = (url) => decodeURI(url.pathname).toLowerCase().replace(/\/$/, "/default.aspx");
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
        const m = first?.nodeType === Node.TEXT_NODE && first.textContent.match(/^\s*(\d{4}\/\d{1,2}\/\d{1,2})\s*/);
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
      new MutationObserver(splitNews).observe(news, { childList: true, subtree: true });
    }

    // Wide tables: some sit straight in the content root, a form or a
    // cell, so a wide one widened the whole page (on the site itself too).
    // Each outermost table gets a box of its own that scrolls sideways.
    // The registration grid is left out: its day heads stick under the bar,
    // which needs the page to be the scroller.
    for (const table of document.querySelectorAll(".mainContents table:not(table table, #timetable)")) {
      if (table.parentElement.classList.contains("isct-scroll")) continue;
      const box = document.createElement("div");
      box.className = "isct-scroll";
      table.before(box);
      box.append(table);
    }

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
      const opens = [...block.children].find((e) => !["SCRIPT", "STYLE", "BR"].includes(e.tagName) && getComputedStyle(e).display !== "none");
      if (!block.matches(".mainContents") && opens === heading && block.querySelectorAll("h3").length === 1) {
        block.classList.add("isct-card");
        continue;
      }
      const group = [heading];
      for (let n = heading.nextElementSibling; n && n.tagName !== "H3" && !n.querySelector("h3"); n = n.nextElementSibling) group.push(n);
      const card = document.createElement("div");
      card.className = "isct-card";
      heading.before(card);
      card.append(...group);
    }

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
    if (quarters && search && search.nextElementSibling !== quarters) search.after(quarters);
  }
})();
