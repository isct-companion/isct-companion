function schoolDocumentTiming(expectedUrl) {
  // Measure only the document for which the native finish callback was received.
  if (location.href !== expectedUrl) return null;
  const nav = performance.getEntriesByType("navigation")[0];
  if (!nav) return null;
  const ms = (value) => Math.max(0, Math.round(value));
  const resources = performance.getEntriesByType("resource");
  let longest;
  for (const resource of resources) {
    if (!longest || resource.duration > longest.duration) longest = resource;
  }
  const kinds = {
    script: "script",
    css: "css",
    link: "link",
    img: "image",
    image: "image",
    fetch: "fetch",
    xmlhttprequest: "fetch",
    iframe: "frame",
  };
  const paint = performance.getEntriesByName(
    "first-contentful-paint",
    "paint",
  )[0];
  return {
    sampledMs: ms(performance.now()),
    documentHidden: document.hidden,
    dnsMs: ms(nav.domainLookupEnd - nav.domainLookupStart),
    connectMs: ms(nav.connectEnd - nav.connectStart),
    tlsMs:
      nav.secureConnectionStart > 0
        ? ms(nav.connectEnd - nav.secureConnectionStart)
        : null,
    requestStartMs: ms(nav.requestStart),
    responseStartMs: ms(nav.responseStart),
    responseEndMs: ms(nav.responseEnd),
    domContentLoadedMs: ms(nav.domContentLoadedEventEnd),
    loadEndMs: nav.loadEventEnd > 0 ? ms(nav.loadEventEnd) : null,
    firstContentfulPaintMs: paint ? ms(paint.startTime) : null,
    resourceCount: resources.length,
    longestResource: longest
      ? {
          kind: kinds[longest.initiatorType] ?? "other",
          sameOrigin:
            new URL(longest.name, location.href).origin === location.origin,
          durationMs: ms(longest.duration),
          endMs: ms(longest.responseEnd),
        }
      : null,
  };
}
