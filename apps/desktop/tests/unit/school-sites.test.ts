// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type {
  SchoolAuthProfile,
  SchoolSessionSnapshot,
  SchoolSessionState,
} from "@app/generated/persistence";
import {
  defaultTabs,
  groupTab,
  lastVisiblePlace,
  placeTab,
  putUnderMore,
  readTabs,
  showInRow,
  tabsThatFit,
  takeOut,
} from "@app/pages/web/site-tabs";
import { schoolSessions } from "@app/api/school-session";
import { schoolWebBounds } from "@app/platform/school-web-bounds";
import { schoolProfiles } from "@tests/harness";

/**
 * Every school-web contract reachable from the webview: child-webview geometry,
 * the site tabs a window has room for and the session projection the shell
 * renders. Which pages a view may load,
 * open or save from is Core's rule table, tested where it runs
 * (`crates/app-school/src/tests/school__browser*.rs`); how Core reads the school's
 * sign-in pages is tested in `crates/app-school/src/tests/school__pages__login.rs`.
 */

/* ------------------------------------------------------------------ *
 * Site tabs
 * ------------------------------------------------------------------ */

describe("site tabs in the title row", () => {
  const fit = (room: number, current: number) =>
    tabsThatFit({ room, tabs: [100, 80, 120, 40], more: 60, gap: 2 }, [
      current,
    ]);

  it("folds none while the row holds them all, with no room kept for More", () => {
    expect(fit(346, 0)).toEqual([0, 1, 2, 3]);
    expect(fit(345, 0)).toEqual([0, 1]);
  });

  it("keeps the current site's tab, and the order of the rest", () => {
    expect(fit(290, 3)).toEqual([0, 1, 3]);
    // The last tab would fit where the third does not; it still waits.
    expect(fit(290, 0)).toEqual([0, 1]);
    expect(fit(50, 2)).toEqual([2]);
  });

  it("brings a tab back from More to where it shows, not to where it folds again", () => {
    const sizes = { room: 290, tabs: [100, 80, 120], more: 60, gap: 2 };
    // Beside the first two there is room for 44 px more, and none for 60.
    expect(lastVisiblePlace(sizes, 44, [0], true)).toBe(2);
    expect(lastVisiblePlace(sizes, 60, [0], true)).toBe(1);
    // Without a More button to keep, the whole row may fit.
    expect(lastVisiblePlace({ ...sizes, room: 348 }, 42, [0], false)).toBe(3);

    const away = putUnderMore(
      { row: ["kyomu", "library", "tsubame"], more: [] },
      "library",
    );
    expect(away).toEqual({ row: ["kyomu", "tsubame"], more: ["library"] });
    expect(showInRow(away, "library", 1)).toEqual({
      row: ["kyomu", "library", "tsubame"],
      more: [],
    });
    // One that only had no room moves within the row.
    expect(showInRow(away, "tsubame", 0)).toEqual({
      row: ["tsubame", "kyomu"],
      more: ["library"],
    });
  });

  it("gives every site one place, whatever this device had saved", () => {
    const saved = JSON.stringify([
      "tsubame",
      { id: "g", name: "Portals", sites: ["tokyo-portal", "gone", "tsubame"] },
      { id: "empty", name: "Nothing", sites: ["gone"] },
      { id: "broken" },
      null,
    ]);
    const rest = defaultTabs.filter(
      (site) => site !== "tsubame" && site !== "tokyo-portal",
    );
    const portals = { id: "g", name: "Portals", sites: ["tokyo-portal"] };
    // A list alone is a row from before More could be arranged.
    expect(readTabs(saved)).toEqual({
      row: ["tsubame", portals, ...rest],
      more: [],
    });
    expect(
      readTabs(
        JSON.stringify({ row: ["tsubame"], more: [portals, "tsubame"] }),
      ),
    ).toEqual({ row: ["tsubame", ...rest], more: [portals] });
    expect(readTabs("not JSON")).toEqual({ row: [...defaultTabs], more: [] });
  });

  it("moves a site beside a tab, into a group and out again", () => {
    const row = groupTab(["kyomu", "library", "tsubame"], "library", {
      id: "g",
      name: "Rare",
    });
    const group = (...sites: string[]) => ({ id: "g", name: "Rare", sites });
    expect(placeTab(row, "tsubame", "reorder-before", "kyomu")).toEqual([
      "tsubame",
      "kyomu",
      group("library"),
    ]);
    expect(placeTab(row, "g", "reorder-after", "tsubame")).toEqual([
      "kyomu",
      "tsubame",
      group("library"),
    ]);
    const joined = placeTab(row, "tsubame", "combine", "g");
    expect(joined).toEqual(["kyomu", group("library", "tsubame")]);
    expect(takeOut(joined, "library")).toEqual([
      "kyomu",
      group("tsubame"),
      "library",
    ]);
    // The last site out takes the empty group with it.
    expect(takeOut(row, "library")).toEqual(["kyomu", "library", "tsubame"]);
  });
});

/* ------------------------------------------------------------------ *
 * School webview bounds
 * ------------------------------------------------------------------ */

const viewport = (devicePixelRatio = 1) => ({ devicePixelRatio }) as Window;

describe("school webview bounds", () => {
  it("sends the DOM client-area rectangle in physical pixels on Windows", () => {
    expect(
      schoolWebBounds(
        { left: 180.4, top: 32.4, width: 987.6, height: 674.6 },
        viewport(),
        "windows",
      ),
    ).toEqual({ x: 180, y: 32, width: 988, height: 675 });
    // A 125% page: the view covers the pane's physical pixels, edges rounded
    // so it neither falls short of nor overruns the pane.
    expect(
      schoolWebBounds(
        { left: 289, top: 61, width: 987, height: 559 },
        viewport(1.25),
        "windows",
      ),
    ).toEqual({ x: 361, y: 76, width: 1234, height: 699 });
  });

  it("sends the DOM rectangle in points on macOS, the host adding the title bar", () => {
    // The page cannot measure the title bar (WKWebView reports equal inner
    // and outer sizes), so it sends the content rectangle as it is, rounded.
    expect(
      schoolWebBounds(
        { left: 180.4, top: 32.6, width: 987.6, height: 674.4 },
        viewport(),
        "macos",
      ),
    ).toEqual({ x: 180, y: 33, width: 988, height: 674 });
  });

  it("reads the injected native OS when the caller does not name one", () => {
    const scope = window as unknown as Record<string, unknown>;
    scope.__ISCT_COMPANION_NATIVE_OS__ = "windows";
    expect(
      schoolWebBounds(
        { left: 180.4, top: 32.4, width: 987.6, height: 674.6 },
        viewport(),
      ),
    ).toEqual({ x: 180, y: 32, width: 988, height: 675 });
    // Points on macOS: a Retina scale does not multiply them.
    scope.__ISCT_COMPANION_NATIVE_OS__ = "macos";
    expect(
      schoolWebBounds(
        { left: 180, top: 32, width: 988, height: 675 },
        viewport(2),
      ),
    ).toEqual({ x: 180, y: 32, width: 988, height: 675 });
    delete scope.__ISCT_COMPANION_NATIVE_OS__;
  });
});

/* ------------------------------------------------------------------ *
 * School session projection
 * ------------------------------------------------------------------ */

const snapshotOf = (
  revision: number,
  science: SchoolSessionState,
  tokyoTech: SchoolSessionState,
): SchoolSessionSnapshot => ({
  revision,
  profiles: schoolProfiles(science, tokyoTech),
});

const INITIAL_SESSION = snapshotOf(1, "normal", "not-configured");

function sessionBridge(snapshot: SchoolSessionSnapshot = INITIAL_SESSION) {
  let emit: (snapshot: SchoolSessionSnapshot) => void = () => undefined;
  const order: string[] = [];
  const dispose = vi.fn();
  return {
    order,
    dispose,
    emit: (next: SchoolSessionSnapshot) => emit(next),
    onSchoolSession: vi.fn(
      async (callback: (snapshot: SchoolSessionSnapshot) => void) => {
        order.push("listen");
        emit = callback;
        return dispose;
      },
    ),
    schoolSessionSnapshot: vi.fn(async () => {
      order.push("snapshot");
      return snapshot;
    }),
    retrySchool: vi.fn(async (_profile: SchoolAuthProfile) => snapshot),
  };
}

const stateOf = (profile: SchoolAuthProfile) =>
  schoolSessions.get(profile)?.state;

describe("school session projection", () => {
  beforeEach(() => schoolSessions.reset());
  afterEach(() => schoolSessions.reset());

  it("subscribes before reading the initial snapshot and reports nothing until it lands", async () => {
    let resolveSnapshot!: (snapshot: SchoolSessionSnapshot) => void;
    const native = sessionBridge();
    native.schoolSessionSnapshot.mockImplementation(() => {
      native.order.push("snapshot");
      return new Promise<SchoolSessionSnapshot>((resolve) => {
        resolveSnapshot = resolve;
      });
    });
    const detach = schoolSessions.attach(native);
    await vi.waitFor(() =>
      expect(native.order).toEqual(["listen", "snapshot"]),
    );
    expect(schoolSessions.get("science")).toBeUndefined();
    resolveSnapshot(INITIAL_SESSION);
    await vi.waitFor(() =>
      expect(schoolSessions.get("science")).toEqual(
        INITIAL_SESSION.profiles.science,
      ),
    );
    expect(stateOf("tokyo-tech")).toBe("not-configured");
    detach();
  });

  it("does not let an older snapshot overwrite an event received during the read", async () => {
    let resolveSnapshot!: (snapshot: SchoolSessionSnapshot) => void;
    const native = sessionBridge();
    native.schoolSessionSnapshot.mockImplementation(
      () =>
        new Promise<SchoolSessionSnapshot>((resolve) => {
          resolveSnapshot = resolve;
        }),
    );
    schoolSessions.attach(native);
    await vi.waitFor(() => expect(native.onSchoolSession).toHaveBeenCalled());
    native.emit(snapshotOf(3, "normal", "signing-in"));
    resolveSnapshot(snapshotOf(2, "refused", "normal"));
    // The read lands after every pending microtask has run.
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(stateOf("science")).toBe("normal");
    expect(stateOf("tokyo-tech")).toBe("signing-in");
  });

  it("ignores stale and duplicate snapshot revisions", async () => {
    const native = sessionBridge(snapshotOf(4, "normal", "refused"));
    schoolSessions.attach(native);
    await vi.waitFor(() => expect(stateOf("science")).toBe("normal"));
    native.emit(snapshotOf(3, "unavailable", "normal"));
    native.emit(snapshotOf(4, "unavailable", "normal"));
    expect(stateOf("science")).toBe("normal");
    expect(stateOf("tokyo-tech")).toBe("refused");
    native.emit(snapshotOf(5, "unavailable", "normal"));
    expect(stateOf("science")).toBe("unavailable");
    expect(stateOf("tokyo-tech")).toBe("normal");
  });

  it("reference-counts consumers and cleans up before reconnecting", async () => {
    const first = sessionBridge();
    const detachFirst = schoolSessions.attach(first);
    const detachSecond = schoolSessions.attach(first);
    await vi.waitFor(() =>
      expect(first.onSchoolSession).toHaveBeenCalledOnce(),
    );
    detachFirst();
    expect(first.dispose).not.toHaveBeenCalled();
    detachSecond();
    expect(first.dispose).toHaveBeenCalledOnce();

    const second = sessionBridge();
    schoolSessions.attach(second);
    await vi.waitFor(() =>
      expect(second.onSchoolSession).toHaveBeenCalledOnce(),
    );
  });

  it("rejects late events from an old bridge and accepts a new revision epoch", async () => {
    const first = sessionBridge(snapshotOf(8, "normal", "refused"));
    schoolSessions.attach(first);
    await vi.waitFor(() => expect(stateOf("science")).toBe("normal"));

    const second = sessionBridge(
      snapshotOf(0, "not-configured", "not-configured"),
    );
    schoolSessions.attach(second);
    await vi.waitFor(() => expect(stateOf("science")).toBe("not-configured"));
    expect(stateOf("tokyo-tech")).toBe("not-configured");

    first.emit(snapshotOf(99, "refused", "refused"));
    expect(stateOf("science")).toBe("not-configured");
    second.emit(snapshotOf(1, "normal", "not-configured"));
    expect(stateOf("science")).toBe("normal");
  });

  it("preserves revisions across a brief reconnect to the same bridge", async () => {
    const native = sessionBridge(snapshotOf(5, "refused", "normal"));
    const detach = schoolSessions.attach(native);
    await vi.waitFor(() => expect(stateOf("science")).toBe("refused"));
    native.emit(snapshotOf(6, "normal", "normal"));
    detach();
    native.schoolSessionSnapshot.mockResolvedValue(
      snapshotOf(0, "refused", "refused"),
    );

    schoolSessions.attach(native);
    await vi.waitFor(() =>
      expect(native.schoolSessionSnapshot).toHaveBeenCalledTimes(2),
    );
    expect(stateOf("science")).toBe("normal");
  });

  it("applies a Retry answer by revision, and only from the current bridge", async () => {
    const native = sessionBridge(snapshotOf(2, "refused", "normal"));
    schoolSessions.attach(native);
    await vi.waitFor(() => expect(stateOf("science")).toBe("refused"));

    native.retrySchool.mockResolvedValueOnce(snapshotOf(3, "normal", "normal"));
    await schoolSessions.retry(native, "science");
    expect(native.retrySchool).toHaveBeenCalledWith("science");
    expect(stateOf("science")).toBe("normal");

    // An answer older than an event already applied changes nothing.
    native.retrySchool.mockResolvedValueOnce(
      snapshotOf(1, "refused", "normal"),
    );
    await schoolSessions.retry(native, "science");
    expect(stateOf("science")).toBe("normal");

    // A bridge that is no longer attached cannot write into the store.
    const replaced = sessionBridge(
      snapshotOf(0, "not-configured", "not-configured"),
    );
    schoolSessions.attach(replaced);
    await vi.waitFor(() => expect(stateOf("science")).toBe("not-configured"));
    native.retrySchool.mockResolvedValueOnce(snapshotOf(9, "normal", "normal"));
    await schoolSessions.retry(native, "science");
    expect(stateOf("science")).toBe("not-configured");
  });
});
