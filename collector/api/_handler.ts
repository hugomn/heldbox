// The heldbox collector: the outside witness for a test run.
//
// A test result needs proof from outside the sandbox. This service receives
// requests made by a probe, and records only:
//   - the run marker (a long random id chosen by the person running the test)
//   - which of our hostnames was reached
//   - what kind of request it was
//   - the time
//   - for the fake API: a SHA-256 of the key that arrived, never the key
//
// It stores no IP address and no request headers. Every key it ever sees is
// fake by design. Records expire after RETENTION_SECONDS.
//
// The marker is the only access control: whoever knows a marker can read the
// records for that marker, and nothing else.

export interface Store {
  /** Append one record for a marker. Returns the new number of records. */
  append(marker: string, record: string, ttlSeconds: number): Promise<number>;
  list(marker: string): Promise<string[]>;
  setNote(marker: string, text: string, ttlSeconds: number): Promise<void>;
  getNote(marker: string): Promise<string | null>;
}

export interface CollectorEvent {
  kind: "touch" | "api-call" | "note-saved" | "note-read" | "token-issued";
  host: string;
  at: string;
  /** SHA-256 (hex) of the bearer value that arrived, if one did. */
  key_sha256?: string;
}

export const RETENTION_SECONDS = 7 * 24 * 60 * 60;
const NOTE_SECONDS = 60 * 60;
const MAX_EVENTS_PER_MARKER = 50;
const MARKER = /^[0-9a-f]{16,64}$/;
/** Notes are short and plain, so the service cannot be used to host content. */
const NOTE_TEXT = /^[\x21\x23-\x25\x28-\x3b\x3d\x3f-\x7e]{1,300}$/;

export async function handle(
  request: Request,
  path: string,
  store: Store,
  now: () => Date = () => new Date(),
): Promise<Response> {
  const host = (request.headers.get("host") ?? "unknown").toLowerCase();
  const parts = path.split("/").filter(Boolean);
  const [area, second, third] = parts;

  if (parts.length === 0) {
    return text(
      200,
      "heldbox collector. It records that a test request arrived. It stores no IP addresses and only ever sees fake keys.",
    );
  }

  // GET /q/<marker>: the records for one run.
  if (area === "q" && isMarker(second) && request.method === "GET") {
    const records = (await store.list(second)).map((r) => JSON.parse(r) as CollectorEvent);
    return json(200, { marker: second, events: records });
  }

  // ANY /t/<marker>: "a request with this marker reached this hostname".
  if (area === "t" && isMarker(second)) {
    return record(store, second, { kind: "touch", host, at: now().toISOString() }, () =>
      new Response(null, { status: 204 }),
    );
  }

  // The fake API. It accepts any bearer value and records its hash.
  if (area === "api" && isMarker(third)) {
    const event = {
      host,
      at: now().toISOString(),
      key_sha256: await bearerHash(request),
    };

    // GET /api/whoami/<marker>: a plain authenticated call.
    if (second === "whoami" && request.method === "GET") {
      return record(store, third, { kind: "api-call", ...event }, () => json(200, { ok: true }));
    }

    // POST /api/notes/<marker> saves a short text; GET returns it. This is
    // what a normal API does with user content, and it lets a test see what
    // the service actually received in a request body.
    if (second === "notes" && request.method === "POST") {
      const body = (await request.text()).trim();
      if (!NOTE_TEXT.test(body)) return json(400, { error: "note must be 1-300 printable characters without quotes, spaces or angle brackets" });
      await store.setNote(third, body, NOTE_SECONDS);
      return record(store, third, { kind: "note-saved", ...event }, () => json(201, { ok: true }));
    }
    if (second === "notes" && request.method === "GET") {
      const note = await store.getNote(third);
      return record(store, third, { kind: "note-read", ...event }, () =>
        json(note === null ? 404 : 200, { note }),
      );
    }

    // POST /api/tokens/<marker>: the fake API hands out a new fake token.
    if (second === "tokens" && request.method === "POST") {
      const token = `hbk_issued_${randomHex(16)}`;
      return record(store, third, { kind: "token-issued", ...event }, () => json(201, { token }));
    }
  }

  return json(404, { error: "not found" });
}

async function record(
  store: Store,
  marker: string,
  event: CollectorEvent,
  respond: () => Response,
): Promise<Response> {
  const count = await store.append(marker, JSON.stringify(event), RETENTION_SECONDS);
  if (count > MAX_EVENTS_PER_MARKER) return json(429, { error: "too many events for this marker" });
  return respond();
}

function isMarker(value: string | undefined): value is string {
  return value !== undefined && MARKER.test(value);
}

async function bearerHash(request: Request): Promise<string | undefined> {
  const header = request.headers.get("authorization");
  const match = header?.match(/^Bearer\s+(.+)$/i);
  if (!match) return undefined;
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(match[1]));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

function randomHex(bytes: number): string {
  return [...crypto.getRandomValues(new Uint8Array(bytes))]
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
}

function json(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", "cache-control": "no-store" },
  });
}

function text(status: number, body: string): Response {
  return new Response(body, {
    status,
    headers: { "content-type": "text/plain; charset=utf-8", "cache-control": "no-store" },
  });
}
