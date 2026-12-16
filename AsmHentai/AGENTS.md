# AsmHentai Aidoku Extension

- **Upstream Repo:** `keiyoushi/extensions-source`
- **Upstream Branch:** `main`
- **Upstream Path:** `src/all/asmhentai`
- **Multisrc / Lib Dependencies:** `lib-multisrc/galleryadults`
- **Last Synced Upstream Commit:** `0a4572b5c34f355d9c78ceceb8770b84e5cdde49`
- **Known Site Quirks:**
  - Listing/cover/page `<img>` elements use inline `data:` placeholders in `src` and store real URLs in `data-src` (often protocol-relative `//images.asmhentai.com/...`). Always check `data-cfsrc`, `data-src`, `data-lazy-src`, `srcset`, `src`, ignore `data:` URIs, and normalize `//...` -> `https://...` and `/...` -> `https://asmhentai.com/...`.
  - `https://asmhentai.com/popular/` returns HTTP 404; `/popular` is only valid under `/language/{lang}/popular/`, `/tag/{slug}/popular/`, `/artist/{slug}/popular/`, and `/language/speechless/popular/`. When browsing all languages, Popular falls back to `https://asmhentai.com/?page={page}`.
  - Gallery pages render only the first 5 `.preview_thumb` items when `input#t_pages` > 5; remaining thumbnails are fetched via `POST https://asmhentai.com/inc/thumbs_loader.php` with `X-Requested-With: XMLHttpRequest`, `Content-Type: application/x-www-form-urlencoded`, and fields `id`, `dir`, `visible_pages`, `t_pages`, `type=2`, plus optional `_token` from `meta[name=csrf-token]`. Full-size page URLs replace the trailing `t.<ext>` with `.<ext>`.
  - `/random/` redirects (302) to `/g/{id}/`; extract the gallery ID from `input#load_id` / `input#gallery_id` in the returned HTML rather than using `Response::get_url()` so `minAppVersion` remains compatible with Aidoku 0.7+.
  - `images.asmhentai.com` serves images directly without `Referer` (do NOT add `ImageRequestProvider` with `Referer`, as `HEAD` or extra headers can time out).
  - Rate limit: 3 requests/second (`set_rate_limit(3, 1, TimeUnit::Seconds)`).
  - Omit `config.languageSelectType` in `res/source.json`: `AidokuRunner` on iOS defaults to `multiple` when omitted, whereas `"multi"` fails iOS JSON decoding and `"multiple"` fails `aidoku-rs`'s `source.schema.json`.
