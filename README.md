# Aidoku Extensions (AI-Crafted Workshop)

A small personal workshop of Rust/WASM extensions for [Aidoku](https://aidoku.app), ported from upstream sources with an AI co-pilot, compiled to WebAssembly, tested against live sites, and shipped straight to GitHub Pages so my phone gets updates without touching Xcode.

## Add to Aidoku

1. Open **Aidoku** on iOS.
2. Go to **Settings → Source Lists → +**.
3. Paste this URL:
   ```
   https://reishandy.github.io/Aidoku-Extensions/index.min.json
   ```
4. Enable **Show NSFW Sources** in **Settings** if you want to browse adult/NSFW sources, then install from **Browse → +**.

## Included Sources

| Source | ID | Languages | Content Rating | Folder |
| --- | --- | --- | --- | --- |
| AsmHentai | `multi.asmhentai` | `en`, `ja`, `zh` | NSFW | [AsmHentai/](AsmHentai/) |
| Hiperdex | `en.hiperdex` | `en` | Contains NSFW | [Hiperdex/](Hiperdex/) |
| IMHentai | `multi.imhentai` | `en`, `ja`, `es`, `fr`, `ko`, `de`, `ru` | NSFW | [IMHentai/](IMHentai/) |

## Automatic Updates

Whenever an extension is updated and its `"version"` is bumped in `<Source>/res/source.json`, pushing to `main` triggers [the Pages workflow](.github/workflows/pages.yml) to rebuild, verify, and republish `index.min.json`. Pull down to refresh in Aidoku to grab the latest version.
