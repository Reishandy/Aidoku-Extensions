# IMHentai Aidoku Extension

- **Upstream Repo:** `keiyoushi/extensions-source`
- **Upstream Branch:** `main`
- **Upstream Path:** `src/all/imhentai`
- **Multisrc / Lib Dependencies:** `lib-multisrc/galleryadults`
- **Last Synced Upstream Commit:** `0a4572b5c34f355d9c78ceceb8770b84e5cdde49`
- **Known Site Quirks:**
  - Listing titles on `imhentai.xxx` are double-HTML-encoded (e.g. `&amp;#039;`); always run `unescape_html_entities` on extracted `.caption` text.
  - Listing/cover/thumbnail `<img>` elements use `data:image/svg+xml,...` placeholders in `src` and store real URLs in `data-src`; check `data-cfsrc`, `data-src`, `data-lazy-src`, `srcset`, `src`, ignoring `data:` URIs.
  - Gallery URLs use `/gallery/{id}/` (numeric `input#gallery_id`), whereas reader page URLs use `/view/{id}/{page}/`. **Pitfall:** `input#load_id` is an alphanumeric CDN hash (e.g. `4qplbekc8t`), NOT the numeric gallery ID — use `input#gallery_id` for gallery IDs and `input#load_id` only for CDN image URLs and `thumbs_loader.php` (`g_id`).
  - Search responses can return `"Overload... Please use the advanced search"`; detect this string and surface an error rather than returning an empty page silently.
  - Gallery pages embed all page filenames/extensions in `$.parseJSON('{...}')` (combined with `input#load_server`, `input#load_dir`, `input#load_id`, e.g. `https://m2.imhentai.xxx/{load_dir}/{load_id}/{idx}.{ext}`). Fallback uses `.gthumb a img` and `POST /inc/thumbs_loader.php` with form fields `u_id`, `g_id`, `img_dir`, `visible_pages`, `total_pages`, `type=2`, plus optional `_token` and `server`.
  - Upload date on gallery pages is in `li.posted` (`Posted: N years ago`) as well as `.uploaded`; strip optional `"Posted:"` prefix before relative date parsing.
  - Image CDN (`m*.imhentai.xxx`) serves images with empty or browser User-Agent without requiring `Referer` (do NOT add `ImageRequestProvider` unless live tests fail). Bot UAs like `curl`/`Python-urllib` receive HTTP 403.
  - Rate limit: 3 requests/second (`set_rate_limit(3, 1, TimeUnit::Seconds)`).
  - Omit `config.languageSelectType` in `res/source.json` so iOS `AidokuRunner` defaults to `multiple` while still passing `aidoku-rs`'s `source.schema.json`.
