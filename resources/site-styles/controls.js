/* Shared by the site scripts (Core puts it before each one): what the sites'
 * plain controls and tables need to work like present-day ones. */

// Some tables sit straight in the page, so a wide one widened the whole page,
// on the sites themselves too. Each table gets a box of its own that scrolls
// sideways (`.isct-scroll`), unless its parent already scrolls. `always` is
// for a site whose stylesheet makes every table's parent scroll.
const boxWideTables = (selector, { always = false } = {}) => {
  for (const table of document.querySelectorAll(selector)) {
    const parent = table.parentElement;
    if (parent.classList.contains("isct-scroll")) continue;
    if (!always && /auto|scroll/.test(getComputedStyle(parent).overflowX))
      continue;
    const box = document.createElement("div");
    box.className = "isct-scroll";
    table.before(box);
    box.append(table);
  }
};

// A field that narrows a list as the person types: every word has to appear in
// an item's text, whatever its width or case (ＡＢＣ finds abc). `blocks` are
// what the items sit in (a section with its table): one with no item left
// steps aside. Clearing the field, or Esc, brings everything back; the site is
// not asked again. `items` is a function where the page changes its list; the
// answer narrows the list as it is then.
const plain = (text) => text.normalize("NFKC").toLowerCase();
const filterAsTyped = (field, items, { blocks = [], count } = {}) => {
  const apply = () => {
    const words = plain(field.value).split(/\s+/).filter(Boolean);
    const all = typeof items === "function" ? items() : items;
    const left = all.filter((item) => {
      const text = words.length ? plain(item.textContent) : "";
      const match = words.every((word) => text.includes(word));
      item.toggleAttribute("data-isct-filtered", !match);
      return match;
    });
    for (const block of blocks)
      block.toggleAttribute(
        "data-isct-filtered",
        !left.some((item) => block.contains(item)),
      );
    if (count)
      count.textContent = words.length ? `${left.length} / ${all.length}` : "";
  };
  field.addEventListener("input", apply);
  field.addEventListener("keydown", (event) => {
    if (event.key !== "Escape" || !field.value) return;
    field.value = "";
    apply();
  });
  return apply;
};

// Such a field of our own, with the number of items left beside it.
const addFilter = (before, items, blocks) => {
  const label = document.documentElement.lang.startsWith("en")
    ? "Filter"
    : "絞り込み";
  const bar = document.createElement("div");
  bar.className = "isct-filter";
  const field = document.createElement("input");
  field.type = "search";
  field.placeholder = label;
  field.setAttribute("aria-label", label);
  // Enter would send the page's form; the list is already narrowed.
  field.addEventListener("keydown", (event) => {
    if (event.key === "Enter") event.preventDefault();
  });
  const count = document.createElement("output");
  bar.append(field, count);
  before.before(bar);
  return filterAsTyped(field, items, { blocks, count });
};

// Long lists get one. The tables of a page with the same head are one list
// (grades, one table per category), with the field above the first; `section`
// is what holds one of them with its heading. Left alone: tables whose rows
// hang together (cells that span rows) or hold fields, summaries and forms (two
// columns, a value beside its label), and the empty rows some pages pad a table
// with.
const filterLongTables = (selector, section, least = 20) => {
  const lists = new Map();
  for (const table of document.querySelectorAll(selector)) {
    const rows = [...table.rows].filter(
      (row) => row.querySelector("td ~ td ~ td") && row.textContent.trim(),
    );
    const head = table.querySelector("tr:has(th ~ th)");
    if (!rows.length || !head) continue;
    if (
      table.querySelector(
        "table, [rowspan]:not([rowspan='1']), input, select, textarea",
      )
    )
      continue;
    const key = head.textContent.replace(/[\s▲▼]+/g, "");
    if (!lists.has(key)) lists.set(key, { rows: [], blocks: [] });
    const list = lists.get(key);
    list.rows.push(...rows);
    list.blocks.push(
      table.closest(section) ?? table.closest(".isct-scroll") ?? table,
    );
  }
  for (const { rows, blocks } of lists.values()) {
    if (rows.length < least) continue;
    // Above the whole row where the blocks stand side by side: in it, the
    // field would be one more column.
    let first = blocks[0];
    while (/flex|grid/.test(getComputedStyle(first.parentElement).display))
      first = first.parentElement;
    addFilter(first, rows, blocks);
  }
};
