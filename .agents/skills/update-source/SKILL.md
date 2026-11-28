---
name: update-source
description: "Sync an existing Aidoku site folder with newer upstream commits from its tracked GitHub repository."
---

# Update Existing Aidoku Extension

1. Read `<SiteFolder>/AGENTS.md` to extract `<owner>/<repo>`, `<branch>`, `<path>`, any `Multisrc / Lib Dependencies`, and `Last Synced Upstream Commit` (`<old_sha>`).
2. Refresh local Aidoku reference: `git -C Example/aidoku-rs pull --ff-only`.
3. Check for newer commits on `<path>` (and any multisrc dependency paths):
   `gh api "repos/<owner>/<repo>/commits?path=<path>&sha=<branch>&per_page=5" --jq '.[] | "\(.sha) \(.commit.message | split("\n")[0])"'`
4. If newer commits exist, inspect the diff via:
   `gh api "repos/<owner>/<repo>/compare/<old_sha>...<new_sha>"`
   Filter to files matching `<path>` and any listed multisrc dependencies.
5. Apply the selector, endpoint, or header updates to `<SiteFolder>/src/`, increment `version` in `<SiteFolder>/res/source.json`, and update `Last Synced Upstream Commit` in `<SiteFolder>/AGENTS.md`.
6. Run the full Autonomous Build & Test Loop from root `AGENTS.md` until green, then commit and push without co-author trailers.
