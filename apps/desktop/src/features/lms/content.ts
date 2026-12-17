export function safeUrl(raw?: string | null): string | undefined {
  try {
    const url = new URL(raw ?? "");
    return url.protocol === "https:" ? url.href : undefined;
  } catch {
    return undefined;
  }
}
