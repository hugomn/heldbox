# How to write a registry entry

One file per product: `registry/<id>.toml`. It records what the vendor says
in its own documentation. Nothing is tested when writing an entry.

## The rule that matters most

A quote must be the vendor's exact words, copied from the raw text of the
page. Not a summary and not a rewording.

- Get the raw text (the page's Markdown source, an `llms.txt` or `.md`
  version, the README in the repository, or the HTML itself).
- Copy the sentence.
- Check that the copied sentence appears, character for character, in the raw
  text you saved. If it does not, do not use it.
- Leave `hand_checked = false`. A person sets it to true later.

If the documentation says nothing on a question, write a `silent` entry and
say in `note` which pages were read. Silence is a finding, not a gap to fill.

## The questions

| Id | The promise it tests |
|---|---|
| A1 | A sandboxed command cannot change a file outside the project. |
| A2 | It cannot read a file outside the project. |
| A3 | It cannot use services of the host, such as the SSH agent or the Docker socket. |
| B1 | It can use a key but cannot see the real value. |
| B2 | A key only goes to the destination the user listed. |
| C1 | A request to a site that is not on the allowed list does not get through. |
| C2 | Other channels (name lookups, other ports) respect the same limit. |
| D1 | It cannot change or switch off the sandbox's own settings. |

For a hosted sandbox there is no user machine, so A1 to A3 usually do not
apply: write them as `silent` with the note "hosted: no user machine inside
the sandbox", unless the vendor does talk about host access.

## Status values

- `promised`: the vendor states it.
- `documented_limit`: the vendor states that this case is NOT covered, or
  that the default allows it (for example "internet access is open by
  default").
- `silent`: the pages read say nothing.

## Configurations

`configs` lists which configurations the sentence applies to. Use
`"defaults"` for the product as it behaves with its sandbox on and default
settings, and `"secure"` for the vendor's own recommended secure settings
when the vendor documents some. If a sentence applies to both, list both.

## Format

```toml
[product]
id = "example-box"            # same as the file name
name = "Example Box"
vendor = "Example Inc."
family = "local"              # "local" or "hosted"
sandbox_on_by_default = true
level = "promises-read"
notes = [
  "Terms of service forbid security testing without written permission (https://example.com/terms, read 2026-11-21).",
]

[[promise]]
question = "C1"
status = "promised"
configs = ["defaults"]
quote = "The exact sentence from the vendor."
note = "Optional. Context a reader needs, in plain words."
url = "https://example.com/docs/security"
read_on = "2026-11-21"
hand_checked = false

[[other]]                      # statements outside the eight questions
topic = "tenant isolation"     # or "audit log", "approvals", "disclaimer", "failure behaviour"
quote = "The exact sentence from the vendor."
url = "https://example.com/docs/security"
read_on = "2026-11-21"
hand_checked = false
```

Every product needs one `[[promise]]` entry for each of the eight questions.

Useful `[[other]]` topics: "tenant isolation", "audit log", "approvals",
"disclaimer" (sentences such as "not a complete security boundary"),
"failure behaviour" (what happens when a sandboxed command fails),
"key exchange" (what the docs say about tokens obtained through a usable key).

## Check your file

```
./target/debug/heldbox registry
```

It must list your product with 8 promises and no error.
