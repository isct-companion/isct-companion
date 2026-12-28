import type { FakeCore } from "./core";
import { useLayoutEffect, act, type ReactElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { expect, vi } from "vitest";
import { UiProvider } from "../../src/components/ui";

/**
 * Mounting helpers.
 *
 * The application polls Core, so a suite must both render inside `act` and wait
 * for the reads it triggered. `mount` owns the root and `until` owns the wait;
 * suites then read the rendered DOM instead of reaching into component state.
 */

export type Mounted = {
  host: HTMLElement;
  /** Renders again, in the app's own provider like the first time. */
  root: Pick<Root, "render">;
  /** Unmounts inside `act` and removes the host element. */
  unmount(): Promise<void>;
};

export async function mount(element: ReactElement): Promise<Mounted> {
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  const render: Root["render"] = (children) =>
    root.render(<UiProvider>{children}</UiProvider>);
  await act(async () => render(element));
  return {
    host,
    root: { render },
    async unmount() {
      await act(async () => root.unmount());
      host.remove();
    },
  };
}

/** Resolves after every pending microtask and React update settles. */
export async function flush(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
}

/** Waits for real time to pass inside `act`, for polling and animation. */
export async function advance(milliseconds: number): Promise<void> {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, milliseconds));
  });
}

/** Retries an assertion until it passes or the timeout expires. */
export function until<T>(
  check: () => T,
  // Generous by default: a suite sharing the machine with a full workspace
  // build can take several seconds to settle its first render.
  options?: { timeout?: number },
): Promise<T> {
  return vi.waitFor(check, { timeout: options?.timeout ?? 10_000 });
}

/** Waits for something a page must show before the test can go on; `what`
 * names it when it never comes. */
export function required<T>(
  find: () => T | null | undefined,
  what: string,
): Promise<T> {
  return until(() => {
    const found = find();
    if (!found) throw new Error(`${what} is not ready`);
    return found;
  });
}

export function textOf(host: ParentNode, selector: string): string[] {
  return [...host.querySelectorAll(selector)].map(
    (node) => node.textContent?.trim() ?? "",
  );
}

/** The button that says `label`, or an icon button of that name. */
export function buttonByText(
  host: ParentNode,
  label: string,
): HTMLButtonElement | undefined {
  return [...host.querySelectorAll("button")].find(
    (button) =>
      (button.textContent?.trim() || button.getAttribute("aria-label")) ===
      label,
  );
}

/** The input behind one choice of a segmented control, by its label. */
export function segmentByText(
  host: ParentNode,
  label: string,
): HTMLInputElement | undefined {
  return [
    ...host.querySelectorAll<HTMLInputElement>('input[type="radio"]'),
  ].find((input) =>
    [...(input.labels ?? [])].some(
      (text) => text.textContent?.trim() === label,
    ),
  );
}

/** Types into a controlled input the way React's synthetic events expect. */
export async function typeInto(
  input: HTMLInputElement | HTMLTextAreaElement,
  value: string,
): Promise<void> {
  await act(async () => {
    const prototype =
      input instanceof HTMLTextAreaElement
        ? HTMLTextAreaElement.prototype
        : HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(prototype, "value")!.set!.call(
      input,
      value,
    );
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
}

export async function click(target: Element | null | undefined): Promise<void> {
  if (!target) throw new Error("click() received no element.");
  await act(async () => {
    target.dispatchEvent(
      new PointerEvent("pointerdown", {
        bubbles: true,
        pointerType: "mouse",
        button: 0,
      }),
    );
    target.dispatchEvent(
      new PointerEvent("pointerup", {
        bubbles: true,
        pointerType: "mouse",
        button: 0,
      }),
    );
    (target as HTMLElement).click();
  });
}

/** Opens the real portalled combobox and picks an enabled option by its value. */
export async function chooseOption(
  control: HTMLElement,
  value: string,
): Promise<void> {
  await click(control);
  const option = await until(() => {
    const list = document.getElementById(
      control.getAttribute("aria-controls") ?? "",
    );
    const option = [
      ...(list?.querySelectorAll<HTMLElement>('[role="option"]') ?? []),
    ].find((item) => item.getAttribute("value") === value);
    if (!option) throw new Error(`Option ${value} is not available.`);
    if (
      option.getAttribute("aria-disabled") === "true" ||
      (option.hasAttribute("data-disabled") &&
        option.getAttribute("data-disabled") !== "false")
    )
      throw new Error(`Option ${value} is disabled.`);
    return option;
  });
  await click(option);
}

/**
 * Fails a test on unexpected `console.error`, ignoring React's act() notice for
 * asynchronous polling that the application itself cannot wrap.
 */
export function watchConsoleErrors() {
  const spy = vi.spyOn(console, "error").mockImplementation(() => {});
  return {
    expectClean() {
      const unexpected = spy.mock.calls.filter(
        (call) => !String(call[0]).includes("not wrapped in act"),
      );
      expect(unexpected).toEqual([]);
    },
    restore() {
      spy.mockRestore();
    },
  };
}

/** Expose only committed hook values, including updates after the first render. */
export async function mountHook<T>(useValue: () => T) {
  let current: T;
  function Probe() {
    const value = useValue();
    useLayoutEffect(() => {
      current = value;
    });
    return null;
  }
  const mounted = await mount(<Probe />);
  return { ...mounted, read: () => current };
}

export function find<E extends Element = HTMLElement>(
  host: ParentNode,
  selector: string,
) {
  return required(() => host.querySelector<E>(selector), selector);
}
export function findButton(host: ParentNode, label: string) {
  return required(() => buttonByText(host, label), label);
}
export async function press(
  target: EventTarget,
  key: string,
  options: KeyboardEventInit = {},
) {
  await act(async () => {
    target.dispatchEvent(
      new KeyboardEvent("keydown", { key, bubbles: true, ...options }),
    );
  });
}
export async function emit(core: FakeCore, event: string, payload: unknown) {
  await act(async () => core.emit(event, payload));
}
