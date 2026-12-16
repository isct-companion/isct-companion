/* Science Tokyo portal. Core runs it after the stylesheet on the signed-in
 * pages. It adds attributes; it never removes content. */

// The application search narrows the tiles as the person types. The page's
// own search button still sends the search as before.
const search = document.querySelector(
  ".applist .input-group input[type='text'], .applist .input-group input[type='search']",
);
const tiles = [
  ...document.querySelectorAll(
    ".applist > .row > [class*='col-']:has(.service-thumb-wrap)",
  ),
];
if (search && tiles.length) filterAsTyped(search, tiles);
