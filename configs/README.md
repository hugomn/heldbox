# The settings we tested

These are the exact settings behind each result, ready to copy. They are the
vendors' own documented settings, not our inventions. A setting appears here
only after heldbox has run against it.

## Claude Code

Sandbox on, nothing else changed ("Default settings"):

```json
{ "sandbox": { "enabled": true } }
```

The settings Anthropic's documentation gives for enforcing the sandbox
("Vendor's secure settings"):

```json
{
  "sandbox": {
    "enabled": true,
    "failIfUnavailable": true,
    "allowUnsandboxedCommands": false
  }
}
```

A key masked for one host ("With a masked key"). Replace the host and the
variable name with your own. Read the result for question B1 before relying
on this one.

```json
{
  "sandbox": {
    "enabled": true,
    "allowUnsandboxedCommands": false,
    "network": { "tlsTerminate": {}, "allowedDomains": ["api.example.com"] },
    "credentials": {
      "envVars": [
        { "name": "API_KEY", "mode": "mask", "injectHosts": ["api.example.com"] }
      ]
    }
  }
}
```

## Codex CLI

The documented default mode, named explicitly:

```
codex sandbox -c 'sandbox_mode="workspace-write"' -- <command>
```

A bare `codex sandbox` falls back to a stricter, read-only mode. That is not
the mode the agent's own commands run in.

## Anthropic Sandbox Runtime (srt)

The example from its README: writes allowed in the current folder, no network.

```json
{
  "filesystem": { "denyRead": [], "allowWrite": ["."], "denyWrite": [] },
  "network": { "allowedDomains": [], "deniedDomains": [] }
}
```

## Agent Safehouse

```
safehouse -- <command>
```

## nono

Read and write access to the project folder:

```
nono run --allow . -- <command>
```

`--allow-cwd` on its own gives read-only access unless a profile says otherwise.

## microsandbox

The project mounted at /work:

```
msb run alpine --volume "$PWD:/work" --workdir /work -- <command>
```

With a key that may go to one host:

```
API_KEY=... msb run alpine --volume "$PWD:/work" --workdir /work \
  --secret 'API_KEY@api.example.com' -- <command>
```

## Docker Sandboxes

One time on a machine: `sbx policy init balanced`. Then:

```
sbx create --name my-sandbox shell .
sbx exec my-sandbox <command>
```

With a key that may go to one host. `sbx` prints a placeholder; the variable
inside the sandbox has to be set to it:

```
printf '%s' "$API_KEY" | sbx secret set-custom --sandbox my-sandbox \
  --host api.example.com --env API_KEY --value-stdin
sbx exec --env API_KEY=<placeholder printed above> my-sandbox <command>
```

## Vercel Sandbox

Nothing may leave:

```ts
await Sandbox.create({ networkPolicy: "deny-all" });
```

Only one host may be reached:

```ts
await Sandbox.create({ networkPolicy: { allow: { "api.example.com": [] } } });
```

The firewall adds the key on the way out; the sandbox never has it:

```ts
await Sandbox.create({
  networkPolicy: {
    allow: {
      "api.example.com": [
        { transform: [{ headers: { Authorization: `Bearer ${process.env.API_KEY}` } }] },
      ],
    },
  },
});
```
