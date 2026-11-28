---
name: port-source
description: "Port a Mihon (or other GitHub-hosted) extension from a GitHub directory URL into a new Aidoku Rust extension folder and verify it end-to-end."
---

# Port Extension to Aidoku

1. Parse the user-provided GitHub URL into `<owner>/<repo>`, `<branch>`, and `<path>` (e.g., `https://github.com/<owner>/<repo>/tree/<branch>/<path>`). Do not hardcode any repository name.
2. Refresh the local Aidoku SDK reference if stale:
   `git -C Example/aidoku-rs pull --ff-only`
3. Fetch the latest commit SHA for `<path>` via `gh api`:
   `gh api "repos/<owner>/<repo>/commits?path=<path>&sha=<branch>&per_page=1" --jq '.[0].sha'`
4. List and read all files in `<path>` via `gh api "repos/<owner>/<repo>/contents/<path>?ref=<branch>"` (starting with `build.gradle.kts` and `.kt` files). If `build.gradle.kts` references a shared base class (such as `lib-multisrc/<theme>` or `lib/<helper>`), fetch and read those files from the same `<owner>/<repo>` via `gh api`.
5. Create `<SiteName>/`, scaffold with `aidoku init`, and create `<SiteName>/AGENTS.md` using this format:
   - **Upstream Repo:** `<owner>/<repo>`
   - **Upstream Branch:** `<branch>`
   - **Upstream Path:** `<path>`
   - **Multisrc / Lib Dependencies:** `<paths or none>`
   - **Last Synced Upstream Commit:** `<commit-sha>`
   - **Known Site Quirks:** `<Cloudflare, headers, CDN notes>`
6. Port the scraper logic to Rust using `@Example/aidoku-rs/examples/example-source/` and `@Example/aidoku-rs/book/` as the exact API template.
7. Run the full Autonomous Build & Test Loop from root `AGENTS.md` until tests pass and the `.aix` artifact packages and verifies cleanly.
8. Commit and push cleanly without any co-author trailers.
