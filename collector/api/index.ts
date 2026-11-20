// Vercel entry point. Every path is rewritten here (see vercel.json) with the
// original path in the `p` query parameter.
//
// NOT DEPLOYED YET. Before the first deploy, check this file against the
// current Vercel Functions and Upstash documentation.

import { Redis } from "@upstash/redis";

import { handle, type Store } from "../src/handler.ts";

const redis = Redis.fromEnv();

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

async function entry(request: Request): Promise<Response> {
  const url = new URL(request.url);
  const path = `/${url.searchParams.get("p") ?? ""}`;
  return handle(request, path, store);
}

export const GET = entry;
export const POST = entry;
export const PUT = entry;
export const HEAD = entry;
