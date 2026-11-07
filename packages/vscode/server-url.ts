export const DEFAULT_SERVER_URL = "http://localhost:8080";

export function normalizeServerUrl(input: unknown): string {
  try {
    const raw = (input ?? "").toString().trim();
    if (!raw) return DEFAULT_SERVER_URL;

    const withScheme = /^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(raw)
      ? raw
      : `http://${raw}`;
    const u = new URL(withScheme);
    const protocol = String(u.protocol || "").toLowerCase();
    if (protocol !== "http:" && protocol !== "https:")
      return DEFAULT_SERVER_URL;
    const host = String(u.hostname || "").toLowerCase();
    // URL reports an IPv6 hostname with its brackets.
    if (host === "0.0.0.0" || host === "[::]") {
      const port = u.port ? `:${u.port}` : "";
      return `${protocol}//localhost${port}`;
    }
    return u.origin;
  } catch {
    return DEFAULT_SERVER_URL;
  }
}
