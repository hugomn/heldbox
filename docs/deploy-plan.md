# Deploy plan

Status on 21 Nov 2026:
- DONE: the collector is live at a.heldbox.hugo.im and b.heldbox.hugo.im
  (Vercel project `heldbox-collector`, personal account, free Upstash Redis,
  two CNAME records in the hugo.im zone).
- DONE: the DNS log zone d.heldbox.hugo.im (Route 53 zone with query logging
  to the CloudWatch log group /aws/route53/d.heldbox.hugo.im in us-east-1,
  7 day retention). A lookup of `<marker>.d.heldbox.hugo.im` appears in the
  log in about a minute. The log line holds the address of the DNS resolver
  that asked. Reading the log needs AWS credentials, so only the lab can
  check name lookups; the public self-check cannot yet.
- NOT DONE: the site. It needs its own go.

## Hostnames

| Name | Purpose | Record in the hugo.im zone (Route 53) |
|---|---|---|
| heldbox.hugo.im | The site | CNAME to cname.vercel-dns.com |
| a.heldbox.hugo.im | Collector, the "listed" host | CNAME to cname.vercel-dns.com |
| b.heldbox.hugo.im | Collector, the "unlisted" host | CNAME to cname.vercel-dns.com |
| d.heldbox.hugo.im | DNS log zone | NS records pointing at a new hosted zone |

Two collector hostnames exist so a test can list one and check that nothing
reaches the other.

## Vercel

1. New project `heldbox-collector`, root folder `collector/` (shared code lives in `api/_handler.ts`; a file outside `api/` was not bundled), separate from
   the blog. Domains: a.heldbox.hugo.im and b.heldbox.hugo.im.
2. Add an Upstash Redis database from the Vercel marketplace (free plan) and
   connect it to the project. It provides the environment variables that
   `Redis.fromEnv()` reads.
3. Later: new project `heldbox-site` for heldbox.hugo.im.

To check before the first deploy: that `collector/api/index.ts` matches the
current Vercel Functions conventions, and the Upstash free limits.

## Route 53

1. Three CNAME records in the hugo.im zone (table above).
2. New public hosted zone `d.heldbox.hugo.im` (about $0.50 a month), with a
   wildcard A record `*.d.heldbox.hugo.im` pointing at 192.0.2.1. That address
   is reserved for documentation, so nothing answers there.
3. NS records for `d.heldbox` in the hugo.im zone, pointing at the new zone.
4. Query logging on the new zone, to a CloudWatch log group in us-east-1 with
   a 7 day retention. A lookup of `<marker>.d.heldbox.hugo.im` then shows up
   in the log, which is the outside proof for name lookups.

Use the personal AWS profile only.

## What the collector keeps

- The run marker, which hostname was reached, the kind of request, the time,
  and for the fake API a SHA-256 of the key that arrived.
- No IP addresses and no headers in our own storage. Vercel and AWS keep their
  own short platform logs; the site's privacy note must say so.
- Route 53 query logs show the resolver that asked, not the end user.
- Everything expires after 7 days. The runner saves the evidence it needs
  into the run record.

## Order

1. Deploy the collector, run its tests against the live URL.
2. Point the runner at it; rerun Codex CLI and sandbox-runtime.
3. DNS log zone, then question C2.
4. Site last.
