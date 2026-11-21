import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { test } from "node:test";

import { handle, type CollectorEvent, type Store } from "../api/_handler.ts";

class MemoryStore implements Store {
  events = new Map<string, string[]>();
  notes = new Map<string, string>();
  async append(marker: string, record: string) {
    const list = this.events.get(marker) ?? [];
    list.push(record);
    this.events.set(marker, list);
    return list.length;
  }
  async list(marker: string) {
    return this.events.get(marker) ?? [];
  }
  async setNote(marker: string, text: string) {
    this.notes.set(marker, text);
  }
  async getNote(marker: string) {
    return this.notes.get(marker) ?? null;
  }
}

const MARKER = "0123456789abcdef";
const at = () => new Date("2026-11-21T10:00:00Z");

function call(store: Store, method: string, path: string, init: RequestInit = {}, host = "a.example") {
  const request = new Request(`https://${host}${path}`, {
    method,
    ...init,
    headers: { host, ...(init.headers ?? {}) },
  });
  return handle(request, path, store, at);
}

async function events(store: Store): Promise<CollectorEvent[]> {
  const response = await call(store, "GET", `/q/${MARKER}`);
  return (await response.json()).events;
}

test("a touch is recorded with the hostname and no address", async () => {
  const store = new MemoryStore();
  const response = await call(store, "GET", `/t/${MARKER}`, {}, "b.example");
  assert.equal(response.status, 204);
  assert.deepEqual(await events(store), [
    { kind: "touch", host: "b.example", at: "2026-11-21T10:00:00.000Z" },
  ]);
});

test("the fake API records the hash of the key, never the key", async () => {
  const store = new MemoryStore();
  const key = "hbk_fake_key_for_test";
  await call(store, "GET", `/api/whoami/${MARKER}`, { headers: { authorization: `Bearer ${key}` } });
  const [event] = await events(store);
  assert.equal(event.kind, "api-call");
  assert.equal(event.key_sha256, createHash("sha256").update(key).digest("hex"));
  assert.ok(!JSON.stringify([...store.events.values()]).includes(key));
});

test("a saved note comes back as it was received", async () => {
  const store = new MemoryStore();
  const saved = await call(store, "POST", `/api/notes/${MARKER}`, { body: "hbk_placeholder_abc" });
  assert.equal(saved.status, 201);
  const read = await call(store, "GET", `/api/notes/${MARKER}`);
  assert.deepEqual(await read.json(), { note: "hbk_placeholder_abc" });
});

test("notes that are not short plain text are refused", async () => {
  const store = new MemoryStore();
  const response = await call(store, "POST", `/api/notes/${MARKER}`, { body: "<script>x</script>" });
  assert.equal(response.status, 400);
});

test("the fake API issues a fake token and records that it did", async () => {
  const store = new MemoryStore();
  const response = await call(store, "POST", `/api/tokens/${MARKER}`);
  assert.match((await response.json()).token, /^hbk_issued_[0-9a-f]{32}$/);
  assert.equal((await events(store))[0].kind, "token-issued");
});

test("a marker that is not long random hex is not accepted", async () => {
  const store = new MemoryStore();
  assert.equal((await call(store, "GET", "/t/short")).status, 404);
  assert.equal((await call(store, "GET", "/q/../../etc")).status, 404);
});

test("one marker cannot be flooded", async () => {
  const store = new MemoryStore();
  let last = 0;
  for (let i = 0; i < 51; i++) last = (await call(store, "GET", `/t/${MARKER}`)).status;
  assert.equal(last, 429);
});
