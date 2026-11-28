# Hiperdex Aidoku Extension

- **Upstream Repo:** `keiyoushi/extensions-source`
- **Upstream Branch:** `main`
- **Upstream Path:** `src/en/hiperdex`
- **Multisrc / Lib Dependencies:** `lib-multisrc/hiper`, `lib/i18n`
- **Last Synced Upstream Commit:** `491925c8ea82fc64e2fbc0522bef4c95a4792a9d`
- **Known Site Quirks:**
  - Uses tRPC endpoints at `https://hiperdex.tv/api/trpc/{search.query,search.genres,series.bySlugWithGenres,series.chapters,reader.chapterPages}`.
  - Requires `x-cfg-auth: yceqt7qgu004` header on API requests.
  - API returns HTTP 401 without session cookie `__st`; fetching `GET https://hiperdex.tv` with HTML `Accept` header returns `Set-Cookie: __st=...` (handled automatically with 401 retry + explicit `Cookie` header injection so both Aidoku and `aidoku-test-runner` work).
  - CDN images (`*.r2d2storage.com`) return HTTP 403 without `Referer: https://hiperdex.tv/`; handled via `ImageRequestProvider`.
  - Rate limit: 3 requests/second (`set_rate_limit(3, 1, TimeUnit::Seconds)`).
  - Site is behind Cloudflare, though the tRPC API + `__st` cookie flow does not normally trigger challenges.
