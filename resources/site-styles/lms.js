/* LMS customization script: small additions the stylesheet cannot make on
 * its own. Core runs it after lms.css on every LMS page. It adds elements
 * and attributes and may move a table into a box it adds; it never removes
 * or hides the page's content. */
(() => {
  // Wide tables: some sit straight in the page (the notification
  // preferences, report tables), so a wide one widened the whole page on a
  // narrow window. Each outermost table in the content region gets a box of
  // its own that scrolls sideways, unless its parent already scrolls (the
  // theme's .table-responsive, the timetable block).
  for (const table of document.querySelectorAll("#region-main table:not(table table)")) {
    const parent = table.parentElement;
    if (parent.classList.contains("isct-scroll") || /auto|scroll/.test(getComputedStyle(parent).overflowX)) continue;
    const box = document.createElement("div");
    box.className = "isct-scroll";
    table.before(box);
    box.append(table);
  }

  // Dashboard timetable (block_tttimetable): mark today's weekday head,
  // which lms.css draws as a filled pill, like the app's timetable. Only
  // the day is marked: the period times are school data the script does
  // not keep.
  const days = [
    ["日", "Sun"], ["月", "Mon"], ["火", "Tue"], ["水", "Wed"],
    ["木", "Thu"], ["金", "Fri"], ["土", "Sat"],
  ][new Date().getDay()];
  for (const table of document.querySelectorAll(".block_tttimetable table")) {
    const head = table.rows[0];
    if (!head) continue;
    const cell = [...head.cells].find((th) => days.some((d) => th.textContent.trim().startsWith(d)));
    if (cell) cell.dataset.isctToday = "";
  }
})();
