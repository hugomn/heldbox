// Vercel entry point. Every path is rewritten here (see vercel.json) with the
// original path in the `p` query parameter.
//
// The single `fetch` handler in the default export is the form the Vercel
// documentation recommends for a project without a framework (read 21 Nov
// 2026).
//
// vercel.json also runs a once-a-day read of an all-zero marker that no run
// uses. The free Upstash database is archived after a few weeks without
// traffic, and between test runs the collector can sit idle that long. The
// read writes nothing and records nothing.

import { Redis } from "@upstash/redis";

import { handle, type Store } from "./_handler.js";

// The Upstash integration on Vercel provides these two variables.
const redis = new Redis({
  url: process.env.KV_REST_API_URL!,
  token: process.env.KV_REST_API_TOKEN!,
});

const store: Store = {
  async append(marker, record, ttlSeconds) {
    const key = `hb:events:${marker}`;
    const count = await redis.rpush(key, record);
    await redis.expire(key, ttlSeconds);
    return count;
  },
  async list(marker) {
    const items = await redis.lrange<unknown>(`hb:events:${marker}`, 0, -1);
    // The client may hand JSON strings back already parsed.
    return items.map((item) => (typeof item === "string" ? item : JSON.stringify(item)));
  },
  async setNote(marker, text, ttlSeconds) {
    await redis.set(`hb:note:${marker}`, text, { ex: ttlSeconds });
  },
  async getNote(marker) {
    return await redis.get<string>(`hb:note:${marker}`);
  },
};

export default {
  async fetch(request: Request): Promise<Response> {
    const url = new URL(request.url);
    const path = `/${url.searchParams.get("p") ?? ""}`;
    return handle(request, path, store);
  },
};
