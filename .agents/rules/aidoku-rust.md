---
trigger: glob
globs: "**/*.rs, **/Cargo.toml, **/res/*.json"
description: "Aidoku v0.7+ Rust/WASM coding conventions and Cloudflare header discipline."
---

# Aidoku Rust Coding Rules
- Reference `@Example/aidoku-rs/examples/example-source/` for current `aidoku` crate imports and `register_source!` usage.
- Preserve exact `User-Agent`, `Referer`, and custom headers used by the upstream extension to minimize Cloudflare blocks.
- Keep `source.json` `id` immutable across updates; increment the integer `version` field on every functional update.
- Keep `<SiteFolder>/AGENTS.md` in sync with the upstream repo, branch, path, multisrc base, and last synced commit SHA.
