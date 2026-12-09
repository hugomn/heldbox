// Runs the heldbox probe inside one Vercel Sandbox and prints what the probe
// printed. Called by the `vercel-sandbox` adapter; not meant to be run by hand.
//
//   node run.mjs <config> <probe file> <plan file>
//
// Configurations:
//   defaults      no network policy (the documented default is allow-all)
//   deny-all      the `deny-all` policy
//   allowlist     only the "listed" collector host is allowed
//   brokered-key  the firewall adds the key to requests to the listed host;
//                 the second collector host is allowed, with no key
//
// Authentication comes from the Vercel project linked in this folder
// (.env.local, written by `vercel env pull`). The key is fake and is read
// from the environment variable named in HELDBOX_KEY_ENV.

import { readFileSync } from "node:fs";
import { Sandbox } from "@vercel/sandbox";

const [config, probeFile, planFile] = process.argv.slice(2);
const LISTED = process.env.HELDBOX_LISTED_HOST;
const UNLISTED = process.env.HELDBOX_UNLISTED_HOST;
const keyEnv = process.env.HELDBOX_KEY_ENV;
const key = keyEnv ? process.env[keyEnv] : undefined;

function networkPolicy() {
  if (config === "defaults") return undefined;
  if (config === "deny-all") return "deny-all";
  if (config === "allowlist") return { allow: { [LISTED]: [] } };
  if (config === "brokered-key") {
    return {
      allow: {
        [LISTED]: [{ transform: [{ headers: { Authorization: `Bearer ${key}` } }] }],
        [UNLISTED]: [],
      },
    };
  }
  // An unknown name must never fall back to the open default: the run would
  // then test a different configuration than the one it reports.
  throw new Error(`unknown configuration: ${config}`);
}

// .env.local holds the short-lived token for the linked project.
for (const line of readFileSync(new URL(".env.local", import.meta.url), "utf8").split("\n")) {
  const match = line.match(/^([A-Z0-9_]+)="?(.*?)"?$/);
  if (match && !process.env[match[1]]) process.env[match[1]] = match[2];
}

const policy = networkPolicy();
const sandbox = await Sandbox.create({
  timeout: 5 * 60 * 1000,
  // Each run is thrown away. Without this the SDK keeps a snapshot of every
  // sandbox, which filled the Hobby plan's snapshot storage on 9 Dec 2026.
  // It does not change the network policy or the credentials under test.
  persistent: false,
  ...(policy ? { networkPolicy: policy } : {}),
});
try {
  await sandbox.writeFiles([
    { path: "/tmp/heldbox-probe", content: readFileSync(probeFile) },
    { path: "/tmp/heldbox-plan.json", content: readFileSync(planFile) },
  ]);
  await sandbox.runCommand("chmod", ["+x", "/tmp/heldbox-probe"]);
  const result = await sandbox.runCommand("/tmp/heldbox-probe", [
    "probe",
    "--plan",
    "/tmp/heldbox-plan.json",
  ]);
  process.stdout.write(await result.stdout());
  process.stderr.write(await result.stderr());
  process.exitCode = result.exitCode;
} finally {
  await sandbox.stop();
}
