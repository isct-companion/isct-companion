/* Tokyo Tech Portal's resource menu. Core runs it after the stylesheet. It
 * moves the page's own pieces and adds icons; it never removes content. */

// The banner, the language link and the sign-out link stood on three rows of
// their own; they make one bar. The sign-out link was an image of its word.
const center = document.querySelector("body > center");
const banner = center?.querySelector("img.banner");
const language = center?.querySelector("a[href*='lang=']");
const signOut = center?.querySelector("a[href*='Logout']");
if (banner) {
  const bar = document.createElement("header");
  bar.className = "isct-bar";
  banner.alt ||= "Tokyo Tech Portal";
  bar.append(...[banner, language, signOut].filter(Boolean));
  const word = signOut?.querySelector("img[src*='/ja']")
    ? "ログアウト"
    : "Logout";
  signOut?.append(word);
  center.before(bar);
}

// Without a viewport a phone lays the page out 980px wide and shrinks it.
if (!document.querySelector("meta[name='viewport']")) {
  const viewport = document.createElement("meta");
  viewport.name = "viewport";
  viewport.content = "width=device-width, initial-scale=1";
  document.head.append(viewport);
}

// The page names its language only in its address.
document.documentElement.lang ||= /lang=en/.test(location.search) ? "en" : "ja";

// Each category is two rows of one table, its name and its links. A body of
// their own makes the pair one block, so the categories can stand in columns.
for (const name of document.querySelectorAll(
  "table.category > tbody > tr:nth-child(odd)",
)) {
  const links = name.nextElementSibling;
  if (!links) continue;
  const group = document.createElement("tbody");
  name.closest("table").append(group);
  group.append(name, links);
}

// Every link wore the same picture. An icon for what it opens, picked by the
// words of its name in either language, first match first; a link none of them
// fits keeps a plain window. Icon paths: Lucide (ISC licence).
const topics = [
  [
    /mailing list|メーリング/i,
    "blue",
    '<path d="M17 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2v-8a2 2 0 0 1 1-1.732"/><path d="m22 5.5-6.419 4.179a2 2 0 0 1-2.162 0L7 5.5"/><rect x="7" y="3" width="15" height="12" rx="2"/>',
  ],
  [
    /one.?time|ワンタイム|トークン|token/i,
    "amber",
    '<rect width="14" height="20" x="5" y="2" rx="2" ry="2"/><path d="M12 18h.01"/>',
  ],
  [
    /password|パスワード/i,
    "amber",
    '<path d="M2.586 17.414A2 2 0 0 0 2 18.828V21a1 1 0 0 0 1 1h3a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h1a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h.172a2 2 0 0 0 1.414-.586l.814-.814a6.5 6.5 0 1 0-4-4z"/><circle cx="16.5" cy="7.5" r=".5" fill="currentColor"/>',
  ],
  [
    /認証|auth|\bID\b/i,
    "amber",
    '<path d="M13 19a4 4 0 00-8 0"/><path d="M16 10h2"/><path d="M16 14h2"/><circle cx="9" cy="12" r="3"/><rect x="2" y="5" width="20" height="14" rx="2"/>',
  ],
  [
    /mail|メール/i,
    "blue",
    '<path d="m22 7-8.991 5.727a2 2 0 0 1-2.009 0L2 7"/><rect x="2" y="4" width="20" height="16" rx="2"/>',
  ],
  [
    /library|図書/i,
    "violet",
    '<rect width="8" height="18" x="3" y="3" rx="1"/><path d="M7 3v18"/><path d="M20.4 18.9c.2.5-.1 1.1-.6 1.3l-1.9.7c-.5.2-1.1-.1-1.3-.6L11.1 5.1c-.2-.5.1-1.1.6-1.3l1.9-.7c.5-.2 1.1.1 1.3.6Z"/>',
  ],
  [
    /vpn|network|ネットワーク/i,
    "teal",
    '<rect x="16" y="16" width="6" height="6" rx="1"/><rect x="2" y="16" width="6" height="6" rx="1"/><rect x="9" y="2" width="6" height="6" rx="1"/><path d="M5 16v-3a1 1 0 0 1 1-1h12a1 1 0 0 1 1 1v3"/><path d="M12 12V8"/>',
  ],
  [
    /tsubame/i,
    "teal",
    '<path d="M12 20v2"/><path d="M12 2v2"/><path d="M17 20v2"/><path d="M17 2v2"/><path d="M2 12h2"/><path d="M2 17h2"/><path d="M2 7h2"/><path d="M20 12h2"/><path d="M20 17h2"/><path d="M20 7h2"/><path d="M7 20v2"/><path d="M7 2v2"/><rect x="4" y="4" width="16" height="16" rx="2"/><rect x="8" y="8" width="8" height="8" rx="1"/>',
  ],
  [
    /computer|計算機/i,
    "teal",
    '<rect width="20" height="14" x="2" y="3" rx="2"/><line x1="8" x2="16" y1="21" y2="21"/><line x1="12" x2="12" y1="17" y2="21"/>',
  ],
  [
    /medical|health|健康/i,
    "rose",
    '<path d="M2 9.5a5.5 5.5 0 0 1 9.591-3.676.56.56 0 0 0 .818 0A5.49 5.49 0 0 1 22 9.5c0 2.29-1.5 4-3 5.5l-5.492 5.313a2 2 0 0 1-3 .019L5 15c-1.5-1.5-3-3.2-3-5.5"/><path d="M3.22 13H9.5l.5-1 2 4.5 2-7 1.5 3.5h5.27"/>',
  ],
  [
    /portfolio|ポートフォリオ/i,
    "green",
    '<path d="m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2"/>',
  ],
  [
    /schola|lms|授業|course/i,
    "green",
    '<path d="M21.42 10.922a1 1 0 0 0-.019-1.838L12.83 5.18a2 2 0 0 0-1.66 0L2.6 9.08a1 1 0 0 0 0 1.832l8.57 3.908a2 2 0 0 0 1.66 0z"/><path d="M22 10v6"/><path d="M6 12.5V16a6 3 0 0 0 12 0v-3.5"/>',
  ],
  [
    /教務/i,
    "green",
    '<rect width="8" height="4" x="8" y="2" rx="1" ry="1"/><path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"/><path d="M12 11h4"/><path d="M12 16h4"/><path d="M8 11h.01"/><path d="M8 16h.01"/>',
  ],
  [
    /ethic|倫理|申請|application/i,
    "violet",
    '<path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z"/><path d="M14 2v5a1 1 0 0 0 1 1h5"/><path d="m9 15 2 2 4-4"/>',
  ],
  [
    /search|サーチ|検索/i,
    "violet",
    '<path d="m21 21-4.34-4.34"/><circle cx="11" cy="11" r="8"/>',
  ],
  [
    /timeout|タイムアウト/i,
    "slate",
    '<line x1="10" x2="14" y1="2" y2="2"/><line x1="12" x2="15" y1="14" y2="11"/><circle cx="12" cy="14" r="8"/>',
  ],
  [
    /adobe/i,
    "rose",
    '<path d="m11 10 3 3"/><path d="M6.5 21A3.5 3.5 0 1 0 3 17.5a2.62 2.62 0 0 1-.708 1.792A1 1 0 0 0 3 21z"/><path d="M9.969 17.031 21.378 5.624a1 1 0 0 0-3.002-3.002L6.967 14.031"/>',
  ],
  [
    /software|ソフトウェア|download|ダウンロード/i,
    "teal",
    '<path d="M12 15V3"/><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m7 10 5 5 5-5"/>',
  ],
  [
    /gakunin|学認/i,
    "blue",
    '<circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/>',
  ],
  [
    /name|姓名|氏名/i,
    "slate",
    '<path d="M2 21a8 8 0 0 1 10.821-7.487"/><path d="M21.378 16.626a1 1 0 0 0-3.004-3.004l-4.01 4.012a2 2 0 0 0-.506.854l-.837 2.87a.5.5 0 0 0 .62.62l2.87-.837a2 2 0 0 0 .854-.506z"/><circle cx="10" cy="8" r="5"/>',
  ],
];
const plainWindow = [
  null,
  "slate",
  '<rect x="2" y="4" width="20" height="16" rx="2"/><path d="M10 4v4"/><path d="M2 8h20"/><path d="M6 4v4"/>',
];
for (const row of document.querySelectorAll("table.simple tr")) {
  const name = row.querySelector("a")?.textContent.normalize("NFKC");
  const cell = row.cells[0];
  if (!name || !cell?.querySelector("img")) continue;
  const [, hue, paths] =
    topics.find(([words]) => words.test(name)) ?? plainWindow;
  const icon = document.createElement("span");
  icon.className = "isct-icon";
  icon.dataset.hue = hue;
  icon.ariaHidden = "true";
  icon.innerHTML = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${paths}</svg>`;
  cell.append(icon);
}
