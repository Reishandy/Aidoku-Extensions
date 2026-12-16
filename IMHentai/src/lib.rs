#![no_std]
mod helpers;

use aidoku::{
	Chapter, ContentRating, DeepLinkHandler, DeepLinkResult, DynamicFilters, Filter, FilterValue,
	Home, HomeComponent, HomeComponentValue, HomeLayout, Link, Listing, ListingKind,
	ListingProvider, Manga, MangaPageResult, MangaStatus, MultiSelectFilter, Page, PageContent,
	Result, Source, UpdateStrategy, Viewer,
	alloc::{String, Vec, borrow::Cow, collections::BTreeSet, format, string::ToString, vec},
	helpers::uri::QueryParameters,
	imports::{
		defaults::defaults_get,
		html::{Document, Element, Html},
		net::{Request, TimeUnit, set_rate_limit},
		std::current_date,
	},
	prelude::*,
};
use helpers::{
	ALL_CATEGORIES, ALL_LANGUAGES, BASE_URL, SORT_PARAMS, add_page_uri,
	build_advanced_search_terms, build_query_string, extract_gallery_id, extract_img_url,
	format_advanced_tag, map_lang_code, map_lang_name_to_code, normalize_url,
	parse_relative_date, shorten_title, thumbnail_to_full, unescape_html_entities,
};
use serde_json::Value;

const MAX_TAG_PAGES: i32 = 5;
const MAX_TAGS_PER_MANGA: usize = 255;

struct IMHentai;

impl IMHentai {
	fn selected_languages() -> Vec<&'static str> {
		defaults_get::<Vec<String>>("languages")
			.unwrap_or_default()
			.iter()
			.filter_map(|code| map_lang_code(code))
			.collect()
	}

	fn single_language(langs: &[&'static str]) -> Option<&'static str> {
		if langs.len() == 1 {
			Some(langs[0])
		} else {
			None
		}
	}

	fn popular_url(langs: &[&'static str]) -> String {
		match Self::single_language(langs) {
			Some(lang) => format!("{BASE_URL}/language/{lang}/popular"),
			None => format!("{BASE_URL}/popular"),
		}
	}

	fn latest_url(langs: &[&'static str]) -> String {
		match Self::single_language(langs) {
			Some(lang) => format!("{BASE_URL}/language/{lang}"),
			None => format!("{BASE_URL}/"),
		}
	}

	fn should_short_title() -> bool {
		defaults_get::<bool>("shortTitle").unwrap_or(false)
	}

	fn format_title(raw: &str) -> String {
		let decoded = unescape_html_entities(raw);
		let trimmed = decoded.trim();
		if Self::should_short_title() {
			shorten_title(trimmed)
		} else {
			trimmed.to_string()
		}
	}

	fn get_doc(url: &str) -> Result<Document> {
		let html = Request::get(url)?.string()?;
		if html.contains("Overload... Please use the advanced search") {
			bail!("IMHentai search is overloaded, try again later or use advanced search filters");
		}
		Ok(Html::parse_with_url(&html, url)?)
	}

	fn extract_item_lang(item: &Element) -> String {
		if let Some(links) = item.select(".cat_flag a, a") {
			for link in links {
				let Some(href) = link.attr("href") else {
					continue;
				};
				if href.contains("/language/") || link.select_first(".thumb_flag").is_some() {
					return href
						.trim_end_matches('/')
						.rsplit('/')
						.next()
						.unwrap_or("")
						.to_ascii_lowercase();
				}
			}
		}
		String::new()
	}

	fn parse_listing_doc(
		doc: &Document,
		filter_by_lang: bool,
		selected_langs: &[&'static str],
	) -> MangaPageResult {
		let has_next_page = doc
			.select_first(".pagination li.active + li:not(.disabled), a[rel='next']")
			.is_some();

		struct ParsedItem {
			manga: Manga,
			lang: String,
		}

		let mut parsed: Vec<ParsedItem> = Vec::new();
		if let Some(items) = doc.select("div.thumb") {
			for item in items {
				let Some(href) = item
					.select_first(".inner_thumb a")
					.and_then(|a| a.attr("href"))
				else {
					continue;
				};
				let Some(key) = extract_gallery_id(&href) else {
					continue;
				};
				let raw_title = item
					.select_first(".caption")
					.and_then(|c| c.text())
					.unwrap_or_default();
				let title = Self::format_title(&raw_title);
				if title.is_empty() {
					continue;
				}
				let cover = item
					.select_first(".inner_thumb img")
					.and_then(|img| extract_img_url(&img));
				let lang = Self::extract_item_lang(&item);

				parsed.push(ParsedItem {
					manga: Manga {
						key: key.clone(),
						title,
						cover,
						url: Some(format!("{BASE_URL}/gallery/{key}/")),
						content_rating: ContentRating::NSFW,
						status: MangaStatus::Completed,
						update_strategy: UpdateStrategy::Never,
						..Default::default()
					},
					lang,
				});
			}
		}

		let should_filter = filter_by_lang
			&& !selected_langs.is_empty()
			&& selected_langs.len() < ALL_LANGUAGES.len();
		let entries = if should_filter {
			let filtered: Vec<Manga> = parsed
				.iter()
				.filter(|item| {
					item.lang.is_empty()
						|| item.lang == "speechless"
						|| selected_langs.contains(&item.lang.as_str())
				})
				.map(|item| item.manga.clone())
				.collect();
			if filtered.is_empty() && has_next_page {
				parsed
					.into_iter()
					.next()
					.map(|item| vec![item.manga])
					.unwrap_or_default()
			} else {
				filtered
			}
		} else {
			parsed.into_iter().map(|item| item.manga).collect()
		};

		MangaPageResult {
			entries,
			has_next_page,
		}
	}

	fn fetch_random_entry() -> Result<MangaPageResult> {
		let doc = Self::get_doc(&format!("{BASE_URL}/random/"))?;
		let id = Self::input_id_value(&doc, "gallery_id")
			.filter(|v| v.chars().all(|c| c.is_ascii_digit()))
			.or_else(|| {
				doc.select_first(".left_cover a, .cover a")
					.and_then(|a| a.attr("href"))
					.and_then(|h| extract_gallery_id(&h))
			})
			.ok_or_else(|| error!("Failed to determine random gallery ID"))?;

		let raw_title = doc
			.select_first(".gallery_first h1, h1")
			.and_then(|h| h.text())
			.unwrap_or_else(|| format!("Gallery {id}"));
		let cover = doc
			.select_first(".left_cover img, .cover img")
			.and_then(|img| extract_img_url(&img));

		Ok(MangaPageResult {
			entries: vec![Manga {
				key: id.clone(),
				title: Self::format_title(&raw_title),
				cover,
				url: Some(format!("{BASE_URL}/gallery/{id}/")),
				content_rating: ContentRating::NSFW,
				status: MangaStatus::Completed,
				update_strategy: UpdateStrategy::Never,
				..Default::default()
			}],
			has_next_page: false,
		})
	}

	fn input_id_value(doc: &Document, id: &str) -> Option<String> {
		doc.select_first(format!("input#{id}"))
			.and_then(|el| el.attr("value"))
			.map(|s| s.trim().to_string())
			.filter(|s| !s.is_empty())
	}

	fn append_search_flags(
		params: &mut Vec<String>,
		sort_index: usize,
		selected_categories: Option<&[String]>,
		selected_langs: &[&'static str],
	) {
		for (idx, key) in SORT_PARAMS.iter().enumerate() {
			params.push(format!(
				"{key}={}",
				if idx == sort_index { "1" } else { "0" }
			));
		}
		for cat in ALL_CATEGORIES {
			let active = selected_categories.map_or(true, |cats| cats.iter().any(|c| c == cat));
			params.push(format!("{cat}={}", if active { "1" } else { "0" }));
		}
		for (_, path_name, query_param) in ALL_LANGUAGES {
			let active = selected_langs.is_empty() || selected_langs.contains(&path_name);
			params.push(format!("{query_param}={}", if active { "1" } else { "0" }));
		}
	}

	fn get_info_list(root: &Element, label: &str) -> Vec<String> {
		let expected = format!("{}:", label.to_ascii_lowercase());
		let mut values: Vec<String> = Vec::new();
		let items = root
			.select("ul.galleries_info li")
			.filter(|list| !list.is_empty())
			.or_else(|| root.select("li"));
		if let Some(items) = items {
			for li in items {
				let heading = li
					.select_first(".tags_text")
					.and_then(|s| s.text())
					.unwrap_or_default()
					.trim()
					.to_ascii_lowercase();
				if heading != expected {
					continue;
				}
				if let Some(links) = li.select("a.tag") {
					for link in links {
						let primary = link
							.own_text()
							.unwrap_or_default();
						let primary = primary.trim();
						if !primary.is_empty() {
							values.push(unescape_html_entities(primary));
						}
						if let Some(split_text) =
							link.select_first(".split_tag").and_then(|s| s.text())
						{
							let cleaned = split_text
								.trim()
								.strip_prefix("| ")
								.unwrap_or(split_text.trim())
								.trim();
							if !cleaned.is_empty() {
								values.push(unescape_html_entities(cleaned));
							}
						}
					}
				}
			}
		}
		values.sort();
		values.dedup();
		values
	}

	fn build_description(root: &Element, doc: &Document, full_title: &str) -> Option<String> {
		let mut parts: Vec<String> = Vec::new();
		for label in [
			"Parodies",
			"Characters",
			"Groups",
			"Languages",
			"Categories",
			"Category",
		] {
			let items = Self::get_info_list(root, label);
			if !items.is_empty() {
				parts.push(format!("**{label}**: {}", items.join(", ")));
			}
		}

		let pages = Self::input_id_value(doc, "load_pages").or_else(|| {
			root.select_first("li.pages")
				.and_then(|li| li.text())
				.map(|t| {
					t.trim()
						.strip_prefix("Pages:")
						.unwrap_or(t.trim())
						.trim()
						.to_string()
				})
				.filter(|s| !s.is_empty())
		});
		if let Some(pages) = pages {
			parts.push(format!("**Pages**: {pages}"));
		}

		if let Some(alt) = root
			.select_first("h1 + h2, .subtitle")
			.and_then(|el| el.own_text().or_else(|| el.text()))
			.map(|s| unescape_html_entities(s.trim()))
			.filter(|s| !s.is_empty())
		{
			parts.push(format!("**Alternative title**: {alt}"));
		}

		if Self::should_short_title() && !full_title.trim().is_empty() {
			parts.push(format!("**Full title**: {}", full_title.trim()));
		}

		if parts.is_empty() {
			None
		} else {
			Some(parts.join("\n\n"))
		}
	}

	fn parse_manga_from_doc(&self, doc: &Document, id: &str) -> Result<Manga> {
		let root = doc
			.select_first(".gallery_first")
			.or_else(|| doc.select_first("body"))
			.ok_or_else(|| error!("Gallery details container not found"))?;

		let raw_title = root
			.select_first("h1")
			.and_then(|h| h.text())
			.map(|s| unescape_html_entities(s.trim()))
			.filter(|s| !s.is_empty())
			.unwrap_or_else(|| format!("Gallery {id}"));

		let cover = root
			.select_first(".left_cover img, .cover img")
			.and_then(|img| extract_img_url(&img));
		let mut tags = Self::get_info_list(&root, "Tags");
		if tags.len() > MAX_TAGS_PER_MANGA {
			tags.truncate(MAX_TAGS_PER_MANGA);
		}

		let artists = Self::get_info_list(&root, "Artists");
		let groups = Self::get_info_list(&root, "Groups");
		let authors = if !artists.is_empty() {
			Some(artists.clone())
		} else if !groups.is_empty() {
			Some(groups.clone())
		} else {
			None
		};

		let mut categories = Self::get_info_list(&root, "Categories");
		if categories.is_empty() {
			categories = Self::get_info_list(&root, "Category");
		}
		let is_western = categories
			.iter()
			.any(|c| c.eq_ignore_ascii_case("western"));

		let description = Self::build_description(&root, doc, &raw_title);

		Ok(Manga {
			key: id.to_string(),
			title: Self::format_title(&raw_title),
			cover,
			artists: (!artists.is_empty()).then_some(artists),
			authors,
			description,
			url: Some(format!("{BASE_URL}/gallery/{id}/")),
			tags: (!tags.is_empty()).then_some(tags),
			status: MangaStatus::Completed,
			content_rating: ContentRating::NSFW,
			viewer: if is_western {
				Viewer::LeftToRight
			} else {
				Viewer::RightToLeft
			},
			update_strategy: UpdateStrategy::Never,
			..Default::default()
		})
	}

	fn parse_chapter_from_doc(doc: &Document, id: &str) -> Chapter {
		let root = doc.select_first(".gallery_first");
		let groups = root
			.as_ref()
			.map(|r| Self::get_info_list(r, "Groups"))
			.unwrap_or_default();
		let langs = root
			.as_ref()
			.map(|r| Self::get_info_list(r, "Languages"))
			.unwrap_or_default();
		let language = langs
			.iter()
			.find_map(|l| map_lang_name_to_code(l).map(str::to_string));

		let date_uploaded = doc
			.select_first(".uploaded, .posted")
			.and_then(|el| el.own_text().or_else(|| el.text()))
			.and_then(|t| parse_relative_date(&t, current_date()));

		Chapter {
			key: id.to_string(),
			chapter_number: Some(1.0),
			date_uploaded,
			scanlators: (!groups.is_empty()).then_some(groups),
			url: Some(format!("{BASE_URL}/gallery/{id}/")),
			language,
			..Default::default()
		}
	}

	fn get_server_host(doc: &Document) -> Option<String> {
		if let Some(server_num) = Self::input_id_value(doc, "load_server") {
			let domain = BASE_URL.strip_prefix("https://").unwrap_or("imhentai.xxx");
			return Some(format!("m{server_num}.{domain}"));
		}
		let cover_url = doc
			.select_first(".left_cover img, .cover img")
			.and_then(|img| extract_img_url(&img))?;
		let without_scheme = cover_url
			.strip_prefix("https://")
			.or_else(|| cover_url.strip_prefix("http://"))?;
		without_scheme.split('/').next().map(str::to_string)
	}

	fn try_parse_json_pages(doc: &Document) -> Option<Vec<Page>> {
		let scripts = doc.select("script")?;
		let mut json_slice: Option<String> = None;
		for script in scripts {
			if let Some(data) = script.data() {
				if let Some(start) = data.find("$.parseJSON('") {
					let rest = &data[start + "$.parseJSON('".len()..];
					if let Some(end) = rest.find("');") {
						json_slice = Some(rest[..end].trim().to_string());
						break;
					}
				}
			}
		}

		let json_str = json_slice?;
		let map: serde_json::Map<String, Value> = serde_json::from_str(&json_str).ok()?;
		let load_dir = Self::input_id_value(doc, "load_dir")?;
		let load_id = Self::input_id_value(doc, "load_id")?;
		let server = Self::get_server_host(doc)?;
		let images_uri = format!("https://{server}/{load_dir}/{load_id}");

		let mut entries: Vec<(usize, &str)> = map
			.iter()
			.filter_map(|(k, v)| {
				let idx = k.parse::<usize>().ok()?;
				let raw = v.as_str()?;
				let ext_code = raw.split(',').next().unwrap_or("");
				let ext = match ext_code {
					"p" => "png",
					"b" => "bmp",
					"g" => "gif",
					"w" => "webp",
					_ => "jpg",
				};
				Some((idx, ext))
			})
			.collect();
		entries.sort_by_key(|(idx, _)| *idx);

		if entries.is_empty() {
			return None;
		}

		Some(
			entries
				.into_iter()
				.map(|(idx, ext)| Page {
					content: PageContent::url(format!("{images_uri}/{idx}.{ext}")),
					..Default::default()
				})
				.collect(),
		)
	}

	fn parse_pages_dummy(doc: &Document, mut thumb_urls: Vec<String>, total_pages: usize) -> Vec<Page> {
		if total_pages > thumb_urls.len() {
			if let (Some(load_dir), Some(load_id), Some(server)) = (
				Self::input_id_value(doc, "load_dir"),
				Self::input_id_value(doc, "load_id"),
				Self::get_server_host(doc),
			) {
				if let Some(ext) = thumb_urls
					.first()
					.and_then(|u| u.rsplit('.').next())
					.map(str::to_string)
				{
					let images_uri = format!("https://{server}/{load_dir}/{load_id}");
					for page_num in (thumb_urls.len() + 1)..=total_pages {
						thumb_urls.push(format!("{images_uri}/{page_num}t.{ext}"));
					}
				}
			}
		}

		thumb_urls
			.into_iter()
			.map(|thumb| Page {
				content: PageContent::url(thumbnail_to_full(&thumb)),
				thumbnail: Some(thumb),
				..Default::default()
			})
			.collect()
	}

	fn fetch_thumbs_remaining(
		doc: &Document,
		gallery_url: &str,
		total_pages: usize,
		loaded_pages: usize,
	) -> Result<Vec<String>> {
		let Some(load_id) = Self::input_id_value(doc, "load_id") else {
			return Ok(Vec::new());
		};
		let Some(load_dir) = Self::input_id_value(doc, "load_dir") else {
			return Ok(Vec::new());
		};
		let gallery_id = Self::input_id_value(doc, "gallery_id").unwrap_or_default();

		let total_str = total_pages.to_string();
		let loaded_str = loaded_pages.to_string();
		let mut form = QueryParameters::new();
		form.push("u_id", Some(&gallery_id));
		form.push("g_id", Some(&load_id));
		form.push("img_dir", Some(&load_dir));
		form.push("visible_pages", Some(&loaded_str));
		form.push("total_pages", Some(&total_str));
		form.push("type", Some("2"));

		if let Some(token) = doc
			.select_first("meta[name=csrf-token]")
			.and_then(|m| m.attr("content"))
			.map(|s| s.trim().to_string())
			.filter(|s| !s.is_empty())
		{
			form.push("_token", Some(&token));
		}
		if let Some(server) = Self::input_id_value(doc, "load_server") {
			form.push("server", Some(&server));
		}

		let resp = Request::post(format!("{BASE_URL}/inc/thumbs_loader.php"))?
			.header("X-Requested-With", "XMLHttpRequest")
			.header("Content-Type", "application/x-www-form-urlencoded")
			.header("Referer", gallery_url)
			.body(form.to_string())
			.string()?;

		let fragment = Html::parse_fragment_with_url(&resp, BASE_URL)?;
		let mut urls = Vec::new();
		if let Some(imgs) = fragment.select("a img") {
			for img in imgs {
				if let Some(url) = extract_img_url(&img) {
					urls.push(url);
				}
			}
		}
		Ok(urls)
	}
}

impl Source for IMHentai {
	fn new() -> Self {
		set_rate_limit(3, 1, TimeUnit::Seconds);
		Self
	}

	fn get_search_manga_list(
		&self,
		query: Option<String>,
		page: i32,
		filters: Vec<FilterValue>,
	) -> Result<MangaPageResult> {
		let query_str = query.unwrap_or_default();
		let trimmed_query = query_str.trim();

		if !trimmed_query.is_empty() && trimmed_query.chars().all(|c| c.is_ascii_digit()) {
			if page > 1 {
				return Ok(MangaPageResult {
					entries: Vec::new(),
					has_next_page: false,
				});
			}
			let doc = Self::get_doc(&format!("{BASE_URL}/gallery/{trimmed_query}/"))?;
			let manga = self.parse_manga_from_doc(&doc, trimmed_query)?;
			return Ok(MangaPageResult {
				entries: vec![manga],
				has_next_page: false,
			});
		}

		let mut sort_index: usize = 0;
		let mut selected_categories: Option<Vec<String>> = None;
		let mut included_tags: Vec<String> = Vec::new();
		let mut excluded_tags: Vec<String> = Vec::new();
		let mut adv_tags = String::new();
		let mut parody = String::new();
		let mut artist = String::new();
		let mut character = String::new();
		let mut group = String::new();
		let mut speechless = false;
		let mut random = false;

		for filter in filters {
			match filter {
				FilterValue::Sort { id, index, .. } if id == "sort" => {
					sort_index = (index.max(0) as usize).min(SORT_PARAMS.len() - 1);
				}
				FilterValue::MultiSelect { id, included, .. } if id == "categories" => {
					selected_categories = Some(included);
				}
				FilterValue::MultiSelect {
					id,
					included,
					excluded,
				} if id == "tags" => {
					included_tags.extend(included);
					excluded_tags.extend(excluded);
				}
				FilterValue::Select { id, value } if id == "genre" => {
					let trimmed = value.trim();
					if !trimmed.is_empty() {
						included_tags.push(trimmed.to_string());
					}
				}
				FilterValue::Text { id, value } if id == "adv_tags" => {
					adv_tags = value.trim().to_string();
				}
				FilterValue::Text { id, value } if id == "parody" => {
					parody = value.trim().to_string();
				}
				FilterValue::Text { id, value } if id == "artist" => {
					artist = value.trim().to_string();
				}
				FilterValue::Text { id, value } if id == "character" => {
					character = value.trim().to_string();
				}
				FilterValue::Text { id, value } if id == "group" => {
					group = value.trim().to_string();
				}
				FilterValue::Check { id, value } if id == "speechless" => {
					speechless = value == 1;
				}
				FilterValue::Check { id, value } if id == "random" => {
					random = value == 1;
				}
				_ => {}
			}
		}

		if random {
			if page > 1 {
				return Ok(MangaPageResult {
					entries: Vec::new(),
					has_next_page: false,
				});
			}
			return Self::fetch_random_entry();
		}

		let selected_langs = Self::selected_languages();
		let has_advanced_text = !adv_tags.is_empty()
			|| !parody.is_empty()
			|| !artist.is_empty()
			|| !character.is_empty()
			|| !group.is_empty();
		let use_advanced = has_advanced_text
			|| !excluded_tags.is_empty()
			|| (!included_tags.is_empty() && trimmed_query.is_empty());

		let all_categories_selected = selected_categories
			.as_ref()
			.map_or(true, |cats| ALL_CATEGORIES.iter().all(|c| cats.iter().any(|s| s == c)));

		let (paged_url, filter_by_lang) = if speechless {
			let mut url = format!("{BASE_URL}/language/speechless");
			if sort_index == 0 {
				url.push_str("/popular");
			}
			(add_page_uri(&url, page), false)
		} else if use_advanced {
			let mut params: Vec<String> = Vec::new();
			Self::append_search_flags(
				&mut params,
				sort_index,
				selected_categories.as_deref(),
				&selected_langs,
			);

			let mut adv_keys: Vec<String> = Vec::new();
			for tag in &included_tags {
				if let Some(formatted) = format_advanced_tag("%2B", tag) {
					adv_keys.push(formatted);
				}
			}
			for tag in &excluded_tags {
				if let Some(formatted) = format_advanced_tag("-", tag) {
					adv_keys.push(formatted);
				}
			}
			adv_keys.extend(build_advanced_search_terms("tag", &adv_tags));
			adv_keys.extend(build_advanced_search_terms("parody", &parody));
			adv_keys.extend(build_advanced_search_terms("artist", &artist));
			adv_keys.extend(build_advanced_search_terms("character", &character));
			adv_keys.extend(build_advanced_search_terms("group", &group));

			params.push(format!("key={}", adv_keys.join("+")));
			params.push(format!("page={page}"));
			(format!("{BASE_URL}/advsearch/?{}", params.join("&")), false)
		} else if trimmed_query.is_empty()
			&& included_tags.is_empty()
			&& sort_index <= 1
			&& all_categories_selected
		{
			let base = if sort_index == 0 {
				Self::popular_url(&selected_langs)
			} else {
				Self::latest_url(&selected_langs)
			};
			let filter_lang =
				selected_langs.len() > 1 && selected_langs.len() < ALL_LANGUAGES.len();
			(add_page_uri(&base, page), filter_lang)
		} else {
			let mut params: Vec<String> = Vec::new();
			Self::append_search_flags(
				&mut params,
				sort_index,
				selected_categories.as_deref(),
				&selected_langs,
			);
			let q = build_query_string(&included_tags, trimmed_query);
			params.push(format!("key={q}"));
			params.push(format!("page={page}"));
			(format!("{BASE_URL}/search/?{}", params.join("&")), false)
		};

		let doc = Self::get_doc(&paged_url)?;
		Ok(Self::parse_listing_doc(&doc, filter_by_lang, &selected_langs))
	}

	fn get_manga_update(
		&self,
		mut manga: Manga,
		needs_details: bool,
		needs_chapters: bool,
	) -> Result<Manga> {
		let id = extract_gallery_id(&manga.key).unwrap_or_else(|| manga.key.clone());
		let doc = Self::get_doc(&format!("{BASE_URL}/gallery/{id}/"))?;

		if needs_details {
			let parsed = self.parse_manga_from_doc(&doc, &id)?;
			manga.copy_from(parsed);
		}
		if needs_chapters {
			manga.chapters = Some(vec![Self::parse_chapter_from_doc(&doc, &id)]);
		}
		Ok(manga)
	}

	fn get_page_list(&self, manga: Manga, chapter: Chapter) -> Result<Vec<Page>> {
		let id = extract_gallery_id(&chapter.key)
			.or_else(|| extract_gallery_id(&manga.key))
			.unwrap_or_else(|| manga.key.clone());
		let gallery_url = format!("{BASE_URL}/gallery/{id}/");
		let doc = Self::get_doc(&gallery_url)?;

		if let Some(pages) = Self::try_parse_json_pages(&doc) {
			return Ok(pages);
		}

		let mut thumb_urls: Vec<String> = Vec::new();
		if let Some(imgs) = doc.select(".gthumb a img") {
			for img in imgs {
				if let Some(url) = extract_img_url(&img) {
					thumb_urls.push(url);
				}
			}
		}

		let total_pages = Self::input_id_value(&doc, "load_pages")
			.and_then(|s| s.parse::<usize>().ok())
			.unwrap_or(thumb_urls.len());

		if total_pages > thumb_urls.len() {
			let more =
				Self::fetch_thumbs_remaining(&doc, &gallery_url, total_pages, thumb_urls.len())?;
			if !more.is_empty() {
				thumb_urls.extend(more);
			} else {
				return Ok(Self::parse_pages_dummy(&doc, thumb_urls, total_pages));
			}
		}

		Ok(thumb_urls
			.into_iter()
			.map(|thumb| Page {
				content: PageContent::url(thumbnail_to_full(&thumb)),
				thumbnail: Some(thumb),
				..Default::default()
			})
			.collect())
	}
}

impl ListingProvider for IMHentai {
	fn get_manga_list(&self, listing: Listing, page: i32) -> Result<MangaPageResult> {
		let selected_langs = Self::selected_languages();
		let filter_lang = selected_langs.len() > 1 && selected_langs.len() < ALL_LANGUAGES.len();
		match listing.id.as_str() {
			"popular" => {
				let url = add_page_uri(&Self::popular_url(&selected_langs), page);
				let doc = Self::get_doc(&url)?;
				Ok(Self::parse_listing_doc(&doc, filter_lang, &selected_langs))
			}
			"latest" => {
				let url = add_page_uri(&Self::latest_url(&selected_langs), page);
				let doc = Self::get_doc(&url)?;
				Ok(Self::parse_listing_doc(&doc, filter_lang, &selected_langs))
			}
			"speechless" => {
				let url = add_page_uri(&format!("{BASE_URL}/language/speechless/popular"), page);
				let doc = Self::get_doc(&url)?;
				Ok(Self::parse_listing_doc(&doc, false, &selected_langs))
			}
			"random" => {
				if page > 1 {
					return Ok(MangaPageResult {
						entries: Vec::new(),
						has_next_page: false,
					});
				}
				Self::fetch_random_entry()
			}
			_ => bail!("Unknown listing: {}", listing.id),
		}
	}
}

impl Home for IMHentai {
	fn get_home(&self) -> Result<HomeLayout> {
		let selected_langs = Self::selected_languages();
		let pop_url = add_page_uri(&Self::popular_url(&selected_langs), 1);
		let lat_url = add_page_uri(&Self::latest_url(&selected_langs), 1);
		let speechless_url = add_page_uri(&format!("{BASE_URL}/language/speechless/popular"), 1);

		let requests = vec![
			Request::get(&pop_url)?,
			Request::get(&lat_url)?,
			Request::get(&speechless_url)?,
		];
		let responses = Request::send_all(requests);
		let mut components: Vec<HomeComponent> = Vec::new();
		let filter_lang = selected_langs.len() > 1 && selected_langs.len() < ALL_LANGUAGES.len();

		let configs = [
			(0, "popular", "Popular", filter_lang),
			(1, "latest", "Latest", filter_lang),
			(2, "speechless", "Speechless", false),
		];

		for (idx, id, title, should_filter) in configs {
			if let Some(Ok(resp)) = responses.get(idx) {
				if let Ok(doc) = resp.get_html() {
					let entries: Vec<Link> =
						Self::parse_listing_doc(&doc, should_filter, &selected_langs)
							.entries
							.into_iter()
							.map(Link::from)
							.collect();
					if !entries.is_empty() {
						components.push(HomeComponent {
							title: Some(String::from(title)),
							subtitle: None,
							value: HomeComponentValue::Scroller {
								entries,
								listing: Some(Listing {
									id: String::from(id),
									name: String::from(title),
									kind: ListingKind::Default,
								}),
							},
						});
					}
				}
			}
		}

		Ok(HomeLayout { components })
	}
}

impl DynamicFilters for IMHentai {
	fn get_dynamic_filters(&self) -> Result<Vec<Filter>> {
		let mut requests = Vec::new();
		for page in 1..=MAX_TAG_PAGES {
			let url = add_page_uri(&format!("{BASE_URL}/tags/popular"), page);
			requests.push(Request::get(&url)?);
		}
		let responses = Request::send_all(requests);

		let mut seen_names: BTreeSet<String> = BTreeSet::new();
		let mut pairs: Vec<(String, String)> = Vec::new();

		for resp in responses.into_iter().flatten() {
			let Ok(doc) = resp.get_html() else {
				continue;
			};
			let Some(tag_links) = doc.select("a.tag_btn") else {
				continue;
			};
			for tag in tag_links {
				let raw_name = tag
					.select_first(".list_tag, .tag_name")
					.and_then(|el| el.text())
					.unwrap_or_default();
				let name = unescape_html_entities(raw_name.trim());
				let name = name.trim().to_string();
				if name.is_empty() {
					continue;
				}
				let lower = name.to_ascii_lowercase();
				if seen_names.insert(lower.clone()) {
					pairs.push((name, lower));
				}
			}
		}

		if pairs.is_empty() {
			return Ok(Vec::new());
		}

		pairs.sort_by(|a, b| a.1.cmp(&b.1));

		let mut options: Vec<Cow<'static, str>> = Vec::with_capacity(pairs.len());
		let mut ids: Vec<Cow<'static, str>> = Vec::with_capacity(pairs.len());
		for (name, id) in pairs {
			options.push(Cow::Owned(name));
			ids.push(Cow::Owned(id));
		}

		Ok(vec![
			MultiSelectFilter {
				id: Cow::Borrowed("tags"),
				title: Some(Cow::Borrowed("Tags")),
				is_genre: true,
				can_exclude: true,
				uses_tag_style: true,
				options,
				ids: Some(ids),
				..Default::default()
			}
			.into(),
		])
	}
}

impl DeepLinkHandler for IMHentai {
	fn handle_deep_link(&self, url: String) -> Result<Option<DeepLinkResult>> {
		let Some(normalized) = normalize_url(&url) else {
			return Ok(None);
		};
		let path = normalized
			.strip_prefix("https://")
			.or_else(|| normalized.strip_prefix("http://"))
			.and_then(|rest| rest.find('/').map(|i| &rest[i..]))
			.unwrap_or("");
		let path = path.split(['?', '#']).next().unwrap_or(path);
		let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

		if segments.len() >= 2
			&& segments[0] == "gallery"
			&& segments[1].chars().all(|c| c.is_ascii_digit())
		{
			return Ok(Some(DeepLinkResult::Manga {
				key: segments[1].to_string(),
			}));
		}
		if segments.len() >= 2
			&& segments[0] == "view"
			&& segments[1].chars().all(|c| c.is_ascii_digit())
		{
			let id = segments[1].to_string();
			return Ok(Some(DeepLinkResult::Chapter {
				manga_key: id.clone(),
				key: id,
			}));
		}
		if segments.len() >= 2 && segments[0] == "language" && segments[1] == "speechless" {
			return Ok(Some(DeepLinkResult::Listing(Listing {
				id: String::from("speechless"),
				name: String::from("Speechless"),
				kind: ListingKind::Default,
			})));
		}

		Ok(None)
	}
}

register_source!(
	IMHentai,
	ListingProvider,
	Home,
	DynamicFilters,
	DeepLinkHandler
);

#[cfg(test)]
mod test {
	use super::*;
	use aidoku_test::aidoku_test;

	#[aidoku_test]
	fn test_helpers() {
		assert_eq!(
			normalize_url("//m2.imhentai.xxx/009/4qplbekc8t/cover.jpg"),
			Some(String::from("https://m2.imhentai.xxx/009/4qplbekc8t/cover.jpg"))
		);
		assert_eq!(
			normalize_url("/gallery/386132/"),
			Some(String::from("https://imhentai.xxx/gallery/386132/"))
		);
		assert_eq!(normalize_url("data:image/svg+xml,%3Csvg%3E"), None);

		assert_eq!(unescape_html_entities("Foo &#039;Bar&#x27; &quot;Baz&quot; &amp; Qux"), "Foo 'Bar' \"Baz\" & Qux");
		assert_eq!(
			unescape_html_entities(&unescape_html_entities("It&amp;#039;s fine")),
			"It's fine"
		);

		assert_eq!(
			shorten_title("[Maron ☆ Maron] Gaki ni Modotte Yarinaoshi!!! [English]"),
			"Gaki ni Modotte Yarinaoshi!!!"
		);
		assert_eq!(
			thumbnail_to_full("https://m2.imhentai.xxx/009/4qplbekc8t/1t.jpg"),
			"https://m2.imhentai.xxx/009/4qplbekc8t/1.jpg"
		);
		assert_eq!(
			add_page_uri("https://imhentai.xxx/language/english/popular/", 2),
			"https://imhentai.xxx/language/english/popular/?page=2"
		);
		assert_eq!(
			add_page_uri("https://imhentai.xxx/search/?key=cat", 2),
			"https://imhentai.xxx/search/?key=cat&page=2"
		);
		assert_eq!(
			build_query_string(&[String::from("big breasts")], "cat, girl"),
			"big+breasts,cat,girl"
		);
		assert_eq!(
			build_advanced_search_terms("tag", "big breasts, -yaoi"),
			vec![
				String::from("%2Btag:%22big+breasts%22"),
				String::from("-tag:%22yaoi%22"),
			]
		);
		assert_eq!(
			extract_gallery_id("/gallery/386132/"),
			Some(String::from("386132"))
		);
		assert_eq!(
			extract_gallery_id("https://imhentai.xxx/view/386132/1/"),
			Some(String::from("386132"))
		);
		assert_eq!(extract_gallery_id("386132"), Some(String::from("386132")));

		let now = 1_700_000_000_i64;
		assert_eq!(parse_relative_date("2 hours ago", now), Some(now - 7200));
		assert_eq!(
			parse_relative_date("Posted: 9 years ago", now),
			Some(now - 9 * 365 * 86_400)
		);
		assert_eq!(
			parse_relative_date("yesterday", now),
			Some(now - (now % 86400) - 86400)
		);

		let source = IMHentai::new();
		assert_eq!(
			source
				.handle_deep_link(String::from("https://imhentai.xxx/gallery/386132/"))
				.unwrap(),
			Some(DeepLinkResult::Manga {
				key: String::from("386132"),
			})
		);
		assert_eq!(
			source
				.handle_deep_link(String::from("https://imhentai.xxx/view/386132/3/"))
				.unwrap(),
			Some(DeepLinkResult::Chapter {
				manga_key: String::from("386132"),
				key: String::from("386132"),
			})
		);
		assert_eq!(
			source
				.handle_deep_link(String::from("https://imhentai.xxx/language/speechless/"))
				.unwrap(),
			Some(DeepLinkResult::Listing(Listing {
				id: String::from("speechless"),
				name: String::from("Speechless"),
				kind: ListingKind::Default,
			}))
		);
	}

	#[aidoku_test]
	fn test_listings_and_search() {
		let source = IMHentai::new();

		for id in ["popular", "latest", "speechless", "random"] {
			let res = source
				.get_manga_list(
					Listing {
						id: String::from(id),
						name: String::from(id),
						kind: ListingKind::Default,
					},
					1,
				)
				.expect("listing failed");
			assert!(!res.entries.is_empty(), "listing {id} was empty");
			assert!(!res.entries[0].key.is_empty());
			assert!(!res.entries[0].title.is_empty());
			assert!(
				res.entries[0]
					.url
					.as_deref()
					.unwrap_or("")
					.starts_with("https://imhentai.xxx/gallery/")
			);
		}

		let text_search = source
			.get_search_manga_list(Some(String::from("cat")), 1, Vec::new())
			.expect("text search failed");
		assert!(!text_search.entries.is_empty());

		let id_search = source
			.get_search_manga_list(Some(String::from("386132")), 1, Vec::new())
			.expect("numeric ID search failed");
		assert_eq!(id_search.entries.len(), 1);
		assert_eq!(id_search.entries[0].key, "386132");

		let downloads_search = source
			.get_search_manga_list(
				Some(String::from("cat")),
				1,
				vec![FilterValue::Sort {
					id: String::from("sort"),
					index: 2,
					ascending: false,
				}],
			)
			.expect("downloads sort search failed");
		assert!(!downloads_search.entries.is_empty());

		let adv_tag_search = source
			.get_search_manga_list(
				None,
				1,
				vec![FilterValue::MultiSelect {
					id: String::from("tags"),
					included: vec![String::from("big breasts")],
					excluded: vec![String::from("yaoi")],
				}],
			)
			.expect("advanced tag include+exclude search failed");
		assert!(!adv_tag_search.entries.is_empty());

		let artist_search = source
			.get_search_manga_list(
				None,
				1,
				vec![FilterValue::Text {
					id: String::from("artist"),
					value: String::from("nise kurosaki"),
				}],
			)
			.expect("artist search failed");
		assert!(!artist_search.entries.is_empty());
	}

	#[aidoku_test]
	fn test_dynamic_filters() {
		let source = IMHentai::new();
		let filters = source
			.get_dynamic_filters()
			.expect("get_dynamic_filters failed");
		assert_eq!(filters.len(), 1);
		match &filters[0].kind {
			aidoku::FilterKind::MultiSelect {
				options,
				ids,
				can_exclude,
				..
			} => {
				assert!(*can_exclude);
				assert!(!options.is_empty());
				let ids = ids.as_ref().expect("tag filter ids missing");
				assert_eq!(options.len(), ids.len());
				let unique_opts: BTreeSet<&str> = options.iter().map(|s| s.as_ref()).collect();
				let unique_ids: BTreeSet<&str> = ids.iter().map(|s| s.as_ref()).collect();
				assert_eq!(unique_opts.len(), options.len());
				assert_eq!(unique_ids.len(), ids.len());
			}
			other => panic!("unexpected filter kind: {other:?}"),
		}
	}

	#[aidoku_test]
	fn test_manga_details_and_chapters() {
		let source = IMHentai::new();
		let manga = Manga {
			key: String::from("386132"),
			..Default::default()
		};
		let updated = source
			.get_manga_update(manga, true, true)
			.expect("get_manga_update failed");
		assert!(!updated.title.is_empty());
		assert!(updated.cover.as_deref().unwrap_or("").starts_with("https://"));
		assert!(updated.description.is_some());
		assert!(!updated.tags.as_deref().unwrap_or(&[]).is_empty());
		assert!(!updated.artists.as_deref().unwrap_or(&[]).is_empty());
		assert_eq!(updated.status, MangaStatus::Completed);
		assert_eq!(updated.content_rating, ContentRating::NSFW);
		assert_eq!(updated.update_strategy, UpdateStrategy::Never);

		let chapters = updated.chapters.as_ref().expect("chapters missing");
		assert_eq!(chapters.len(), 1);
		assert_eq!(chapters[0].key, "386132");
		assert_eq!(
			chapters[0].url.as_deref(),
			Some("https://imhentai.xxx/gallery/386132/")
		);
		assert_eq!(chapters[0].language.as_deref(), Some("en"));
		assert!(chapters[0].date_uploaded.is_some());
	}

	#[aidoku_test]
	fn test_page_list_and_image_fetch() {
		let source = IMHentai::new();
		let manga = Manga {
			key: String::from("386132"),
			..Default::default()
		};
		let chapter = Chapter {
			key: String::from("386132"),
			..Default::default()
		};
		let pages = source
			.get_page_list(manga, chapter)
			.expect("get_page_list failed");
		assert!(
			pages.len() >= 500,
			"expected >= 500 pages for gallery 386132, got {}",
			pages.len()
		);

		let first_url = match &pages[0].content {
			PageContent::Url(url, _) => url.clone(),
			other => panic!("unexpected page content: {other:?}"),
		};
		assert!(first_url.starts_with("https://"));
		assert!(!first_url.contains("1t."));

		let resp = Request::get(&first_url)
			.expect("image request build failed")
			.send()
			.expect("image request send failed");
		assert_eq!(resp.status_code(), 200);
	}

	#[aidoku_test]
	fn test_home() {
		let source = IMHentai::new();
		let home = source.get_home().expect("get_home failed");
		assert_eq!(home.components.len(), 3);
		for comp in &home.components {
			if let HomeComponentValue::Scroller { entries, .. } = &comp.value {
				assert!(!entries.is_empty());
			}
		}
	}
}
