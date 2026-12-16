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
	BASE_URL, add_page_uri, build_query_string, extract_gallery_id, extract_img_url,
	map_lang_code, map_lang_name_to_code, normalize_url, parse_relative_date, shorten_title,
	slugify_segment, thumbnail_to_full,
};
use serde_json::Value;

const MAX_TAG_PAGES: i32 = 5;
const MAX_TAGS_PER_MANGA: usize = 255;

struct AsmHentai;

impl AsmHentai {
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
			None => format!("{BASE_URL}/"),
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
		let trimmed = raw.trim();
		if Self::should_short_title() {
			shorten_title(trimmed)
		} else {
			trimmed.to_string()
		}
	}

	fn get_doc(url: &str) -> Result<Document> {
		Ok(Request::get(url)?.html()?)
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
		if let Some(items) = doc.select(".preview_item") {
			for item in items {
				let Some(href) = item.select_first(".image a").and_then(|a| a.attr("href")) else {
					continue;
				};
				let Some(key) = extract_gallery_id(&href) else {
					continue;
				};
				let raw_title = item
					.select_first(".caption")
					.and_then(|c| c.text())
					.unwrap_or_default();
				if raw_title.trim().is_empty() {
					continue;
				}
				let cover = item.select_first(".image img").and_then(|img| extract_img_url(&img));
				let lang = item
					.select_first("a:has(.flag)")
					.and_then(|a| a.attr("href"))
					.map(|h| {
						h.trim_end_matches('/')
							.rsplit('/')
							.next()
							.unwrap_or("")
							.to_ascii_lowercase()
					})
					.unwrap_or_default();

				parsed.push(ParsedItem {
					manga: Manga {
						key: key.clone(),
						title: Self::format_title(&raw_title),
						cover,
						url: Some(format!("{BASE_URL}/g/{key}/")),
						content_rating: ContentRating::NSFW,
						status: MangaStatus::Completed,
						update_strategy: UpdateStrategy::Never,
						..Default::default()
					},
					lang,
				});
			}
		}

		let should_filter = filter_by_lang && !selected_langs.is_empty() && selected_langs.len() < 3;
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
		let id = Self::input_id_value(&doc, "load_id")
			.or_else(|| Self::input_id_value(&doc, "gallery_id"))
			.or_else(|| {
				doc.select_first(".cover a")
					.and_then(|a| a.attr("href"))
					.and_then(|h| extract_gallery_id(&h))
			})
			.ok_or_else(|| error!("Failed to determine random gallery ID"))?;

		let raw_title = doc
			.select_first(".book_page h1, h1")
			.and_then(|h| h.text())
			.unwrap_or_else(|| format!("Gallery {id}"));
		let cover = doc
			.select_first(".book_page .cover img, .cover img")
			.and_then(|img| extract_img_url(&img));

		Ok(MangaPageResult {
			entries: vec![Manga {
				key: id.clone(),
				title: Self::format_title(&raw_title),
				cover,
				url: Some(format!("{BASE_URL}/g/{id}/")),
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

	fn get_info_list(root: &Element, label: &str) -> Vec<String> {
		let expected = format!("{}:", label.to_ascii_lowercase());
		let mut values: Vec<String> = Vec::new();
		if let Some(sections) = root.select(".tags") {
			for section in sections {
				let heading = section
					.select_first("h3")
					.and_then(|h| h.text())
					.unwrap_or_default()
					.trim()
					.to_ascii_lowercase();
				if heading != expected {
					continue;
				}
				if let Some(links) = section.select(".tag_list a") {
					for link in links {
						let primary = link
							.select_first(".tag")
							.and_then(|t| t.own_text())
							.or_else(|| link.own_text())
							.unwrap_or_default();
						let primary = primary.trim();
						if !primary.is_empty() {
							values.push(primary.to_string());
						}
						if let Some(split_text) =
							link.select_first(".split_tag").and_then(|s| s.text())
						{
							let cleaned = split_text.trim().strip_prefix("| ").unwrap_or(split_text.trim()).trim();
							if !cleaned.is_empty() {
								values.push(cleaned.to_string());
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

	fn build_description(book: &Element, doc: &Document, raw_title: &str) -> Option<String> {
		let mut parts: Vec<String> = Vec::new();
		for label in ["Parodies", "Characters", "Groups", "Languages", "Categories", "Category"] {
			let items = Self::get_info_list(book, label);
			if !items.is_empty() {
				parts.push(format!("**{label}**: {}", items.join(", ")));
			}
		}

		let pages = book
			.select_first(".pages h3")
			.and_then(|h| h.own_text())
			.and_then(|t| t.split_once(": ").map(|(_, v)| v.trim().to_string()))
			.filter(|s| !s.is_empty())
			.or_else(|| Self::input_id_value(doc, "t_pages"));
		if let Some(pages) = pages {
			parts.push(format!("**Pages**: {pages}"));
		}

		if let Some(alt) = book
			.select_first("h1 + h2, .subtitle")
			.and_then(|el| el.own_text())
			.map(|s| s.trim().to_string())
			.filter(|s| !s.is_empty())
		{
			parts.push(format!("**Alternative title**: {alt}"));
		}

		if Self::should_short_title() && !raw_title.trim().is_empty() {
			parts.push(format!("**Full title**: {}", raw_title.trim()));
		}

		if parts.is_empty() {
			None
		} else {
			Some(parts.join("\n\n"))
		}
	}

	fn parse_manga_from_doc(&self, doc: &Document, id: &str) -> Result<Manga> {
		let book = doc
			.select_first(".book_page")
			.or_else(|| doc.select_first("body"))
			.ok_or_else(|| error!("Gallery details container not found"))?;

		let raw_title = book
			.select_first("h1")
			.and_then(|h| h.text())
			.map(|s| s.trim().to_string())
			.filter(|s| !s.is_empty())
			.unwrap_or_else(|| format!("Gallery {id}"));

		let cover = book.select_first(".cover img").and_then(|img| extract_img_url(&img));
		let mut tags = Self::get_info_list(&book, "Tags");
		if tags.len() > MAX_TAGS_PER_MANGA {
			tags.truncate(MAX_TAGS_PER_MANGA);
		}

		let artists = Self::get_info_list(&book, "Artists");
		let groups = Self::get_info_list(&book, "Groups");
		let authors = if !artists.is_empty() {
			Some(artists.clone())
		} else if !groups.is_empty() {
			Some(groups.clone())
		} else {
			None
		};

		let mut categories = Self::get_info_list(&book, "Categories");
		if categories.is_empty() {
			categories = Self::get_info_list(&book, "Category");
		}
		let is_western = categories
			.iter()
			.any(|c| c.eq_ignore_ascii_case("western"));

		let description = Self::build_description(&book, doc, &raw_title);

		Ok(Manga {
			key: id.to_string(),
			title: Self::format_title(&raw_title),
			cover,
			artists: (!artists.is_empty()).then_some(artists),
			authors,
			description,
			url: Some(format!("{BASE_URL}/g/{id}/")),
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
		let book = doc.select_first(".book_page");
		let groups = book
			.as_ref()
			.map(|b| Self::get_info_list(b, "Groups"))
			.unwrap_or_default();
		let langs = book
			.as_ref()
			.map(|b| Self::get_info_list(b, "Languages"))
			.unwrap_or_default();
		let language = langs
			.iter()
			.find_map(|l| map_lang_name_to_code(l).map(str::to_string));

		let date_uploaded = doc
			.select_first(".uploaded")
			.and_then(|el| el.own_text())
			.and_then(|t| parse_relative_date(&t, current_date()));

		Chapter {
			key: id.to_string(),
			chapter_number: Some(1.0),
			date_uploaded,
			scanlators: (!groups.is_empty()).then_some(groups),
			url: Some(format!("{BASE_URL}/g/{id}/")),
			language,
			..Default::default()
		}
	}

	fn get_server_host(doc: &Document) -> Option<String> {
		if let Some(server_num) = Self::input_id_value(doc, "load_server") {
			let domain = BASE_URL.strip_prefix("https://").unwrap_or("asmhentai.com");
			return Some(format!("m{server_num}.{domain}"));
		}
		let cover_url = doc
			.select_first(".book_page .cover img, .cover img")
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
				.map(|(idx, ext)| {
					let url = format!("{images_uri}/{idx}.{ext}");
					Page {
						content: PageContent::url(url),
						..Default::default()
					}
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

		let total_str = total_pages.to_string();
		let loaded_str = loaded_pages.to_string();
		let mut form = QueryParameters::new();
		form.push("id", Some(&load_id));
		form.push("dir", Some(&load_dir));
		form.push("visible_pages", Some(&loaded_str));
		form.push("t_pages", Some(&total_str));
		form.push("type", Some("2"));

		if let Some(token) = doc
			.select_first("meta[name=csrf-token]")
			.and_then(|m| m.attr("content"))
			.map(|s| s.trim().to_string())
			.filter(|s| !s.is_empty())
		{
			form.push("_token", Some(&token));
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

impl Source for AsmHentai {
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
			let doc = Self::get_doc(&format!("{BASE_URL}/g/{trimmed_query}/"))?;
			let manga = self.parse_manga_from_doc(&doc, trimmed_query)?;
			return Ok(MangaPageResult {
				entries: vec![manga],
				has_next_page: false,
			});
		}

		let mut popular = true;
		let mut speechless = false;
		let mut random = false;
		let mut tags: Vec<String> = Vec::new();
		let mut artist = String::new();

		for filter in filters {
			match filter {
				FilterValue::Sort { id, index, .. } if id == "sort" => {
					popular = index == 0;
				}
				FilterValue::Check { id, value } if id == "speechless" => {
					speechless = value == 1;
				}
				FilterValue::Check { id, value } if id == "random" => {
					random = value == 1;
				}
				FilterValue::MultiSelect { id, included, .. } if id == "tags" => {
					tags.extend(included);
				}
				FilterValue::Select { id, value } if id == "genre" => {
					if !value.trim().is_empty() {
						tags.push(slugify_segment(&value));
					}
				}
				FilterValue::Text { id, value } if id == "artist" => {
					artist = value.trim().to_string();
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
		let (base_target, filter_by_lang) = if speechless {
			let mut url = format!("{BASE_URL}/language/speechless");
			if popular {
				url.push_str("/popular");
			}
			(url, false)
		} else if !artist.is_empty() && trimmed_query.is_empty() && tags.is_empty() {
			let mut url = format!("{BASE_URL}/artist/{}", slugify_segment(&artist));
			if popular {
				url.push_str("/popular");
			}
			(url, true)
		} else if tags.len() == 1 && trimmed_query.is_empty() && artist.is_empty() {
			let mut url = format!("{BASE_URL}/tag/{}", tags[0]);
			if popular {
				url.push_str("/popular");
			}
			(url, true)
		} else if !tags.is_empty() || !trimmed_query.is_empty() || !artist.is_empty() {
			let mut terms: Vec<String> = tags
				.iter()
				.map(|slug| slug.replace('-', " "))
				.collect();
			if !artist.is_empty() {
				terms.push(artist);
			}
			let q = build_query_string(&terms, trimmed_query);
			let url = if popular {
				format!("{BASE_URL}/search/?q={q}&sort=popular")
			} else {
				format!("{BASE_URL}/search/?q={q}")
			};
			(url, true)
		} else if !popular {
			(Self::latest_url(&selected_langs), selected_langs.len() == 2)
		} else {
			(Self::popular_url(&selected_langs), selected_langs.len() == 2)
		};

		let paged_url = add_page_uri(&base_target, page);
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
		let doc = Self::get_doc(&format!("{BASE_URL}/g/{id}/"))?;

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
		let gallery_url = format!("{BASE_URL}/g/{id}/");
		let doc = Self::get_doc(&gallery_url)?;

		if let Some(pages) = Self::try_parse_json_pages(&doc) {
			return Ok(pages);
		}

		let mut thumb_urls: Vec<String> = Vec::new();
		if let Some(imgs) = doc.select(".preview_thumb a img") {
			for img in imgs {
				if let Some(url) = extract_img_url(&img) {
					thumb_urls.push(url);
				}
			}
		}

		let total_pages = Self::input_id_value(&doc, "t_pages")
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

impl ListingProvider for AsmHentai {
	fn get_manga_list(&self, listing: Listing, page: i32) -> Result<MangaPageResult> {
		let selected_langs = Self::selected_languages();
		match listing.id.as_str() {
			"popular" => {
				let url = add_page_uri(&Self::popular_url(&selected_langs), page);
				let doc = Self::get_doc(&url)?;
				Ok(Self::parse_listing_doc(
					&doc,
					selected_langs.len() == 2,
					&selected_langs,
				))
			}
			"latest" => {
				let url = add_page_uri(&Self::latest_url(&selected_langs), page);
				let doc = Self::get_doc(&url)?;
				Ok(Self::parse_listing_doc(
					&doc,
					selected_langs.len() == 2,
					&selected_langs,
				))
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

impl Home for AsmHentai {
	fn get_home(&self) -> Result<HomeLayout> {
		let selected_langs = Self::selected_languages();
		let pop_base = Self::popular_url(&selected_langs);
		let lat_base = Self::latest_url(&selected_langs);
		let pop_url = add_page_uri(&pop_base, 1);
		let lat_url = add_page_uri(&lat_base, 1);
		let speechless_url = add_page_uri(&format!("{BASE_URL}/language/speechless/popular"), 1);

		let same_pop_lat = pop_base == lat_base;
		let mut requests = vec![Request::get(&pop_url)?];
		if !same_pop_lat {
			requests.push(Request::get(&lat_url)?);
		}
		requests.push(Request::get(&speechless_url)?);

		let responses = Request::send_all(requests);
		let mut components: Vec<HomeComponent> = Vec::new();
		let filter_lang = selected_langs.len() == 2;

		let mut idx = 0;
		if let Some(Ok(resp)) = responses.get(idx) {
			if let Ok(doc) = resp.get_html() {
				let entries: Vec<Link> = Self::parse_listing_doc(&doc, filter_lang, &selected_langs)
					.entries
					.into_iter()
					.map(Link::from)
					.collect();
				if !entries.is_empty() {
					let listing = Listing {
						id: String::from("popular"),
						name: String::from("Popular"),
						kind: ListingKind::Default,
					};
					components.push(HomeComponent {
						title: Some(String::from("Popular")),
						subtitle: None,
						value: HomeComponentValue::Scroller {
							entries,
							listing: Some(listing),
						},
					});
				}
			}
		}
		idx += 1;

		if !same_pop_lat {
			if let Some(Ok(resp)) = responses.get(idx) {
				if let Ok(doc) = resp.get_html() {
					let entries: Vec<Link> =
						Self::parse_listing_doc(&doc, filter_lang, &selected_langs)
							.entries
							.into_iter()
							.map(Link::from)
							.collect();
					if !entries.is_empty() {
						let listing = Listing {
							id: String::from("latest"),
							name: String::from("Latest"),
							kind: ListingKind::Default,
						};
						components.push(HomeComponent {
							title: Some(String::from("Latest")),
							subtitle: None,
							value: HomeComponentValue::Scroller {
								entries,
								listing: Some(listing),
							},
						});
					}
				}
			}
			idx += 1;
		}

		if let Some(Ok(resp)) = responses.get(idx) {
			if let Ok(doc) = resp.get_html() {
				let entries: Vec<Link> = Self::parse_listing_doc(&doc, false, &selected_langs)
					.entries
					.into_iter()
					.map(Link::from)
					.collect();
				if !entries.is_empty() {
					let listing = Listing {
						id: String::from("speechless"),
						name: String::from("Speechless"),
						kind: ListingKind::Default,
					};
					components.push(HomeComponent {
						title: Some(String::from("Speechless")),
						subtitle: None,
						value: HomeComponentValue::Scroller {
							entries,
							listing: Some(listing),
						},
					});
				}
			}
		}

		Ok(HomeLayout { components })
	}
}

impl DynamicFilters for AsmHentai {
	fn get_dynamic_filters(&self) -> Result<Vec<Filter>> {
		let mut requests = Vec::new();
		for page in 1..=MAX_TAG_PAGES {
			let url = add_page_uri(&format!("{BASE_URL}/tags/popular"), page);
			requests.push(Request::get(&url)?);
		}
		let responses = Request::send_all(requests);

		let mut seen_names: BTreeSet<String> = BTreeSet::new();
		let mut seen_slugs: BTreeSet<String> = BTreeSet::new();
		let mut pairs: Vec<(String, String)> = Vec::new();

		for resp in responses.into_iter().flatten() {
			let Ok(doc) = resp.get_html() else {
				continue;
			};
			let Some(tag_links) = doc
				.select(".tags_page .tags a.tag")
				.filter(|list| !list.is_empty())
				.or_else(|| doc.select("a.badge.tag"))
			else {
				continue;
			};
			for tag in tag_links {
				let name = tag.own_text().unwrap_or_default().trim().to_string();
				let Some(href) = tag.attr("href") else {
					continue;
				};
				let slug = href
					.trim_end_matches('/')
					.rsplit('/')
					.next()
					.unwrap_or("")
					.trim()
					.to_string();
				if name.is_empty() || slug.is_empty() {
					continue;
				}
				let name_key = name.to_ascii_lowercase();
				if seen_names.insert(name_key) && seen_slugs.insert(slug.clone()) {
					pairs.push((name, slug));
				}
			}
		}

		if pairs.is_empty() {
			return Ok(Vec::new());
		}

		pairs.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));

		let mut options: Vec<Cow<'static, str>> = Vec::with_capacity(pairs.len());
		let mut ids: Vec<Cow<'static, str>> = Vec::with_capacity(pairs.len());
		for (name, slug) in pairs {
			options.push(Cow::Owned(name));
			ids.push(Cow::Owned(slug));
		}

		Ok(vec![
			MultiSelectFilter {
				id: Cow::Borrowed("tags"),
				title: Some(Cow::Borrowed("Tags")),
				is_genre: true,
				can_exclude: false,
				uses_tag_style: true,
				options,
				ids: Some(ids),
				..Default::default()
			}
			.into(),
		])
	}
}

impl DeepLinkHandler for AsmHentai {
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

		if segments.len() >= 2 && segments[0] == "g" && segments[1].chars().all(|c| c.is_ascii_digit()) {
			return Ok(Some(DeepLinkResult::Manga {
				key: segments[1].to_string(),
			}));
		}
		if segments.len() >= 2
			&& segments[0] == "gallery"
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
	AsmHentai,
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
			normalize_url("//images.asmhentai.com/006/165159/cover.jpg"),
			Some(String::from("https://images.asmhentai.com/006/165159/cover.jpg"))
		);
		assert_eq!(
			normalize_url("/g/165159/"),
			Some(String::from("https://asmhentai.com/g/165159/"))
		);
		assert_eq!(normalize_url("data:image/png;base64,abc"), None);

		assert_eq!(
			shorten_title("[Takatsu] Ou-sama Appli - King App [English]"),
			"Ou-sama Appli - King App"
		);
		assert_eq!(
			thumbnail_to_full("https://images.asmhentai.com/006/165159/1t.jpg"),
			"https://images.asmhentai.com/006/165159/1.jpg"
		);
		assert_eq!(
			add_page_uri("https://asmhentai.com/language/english/popular/", 2),
			"https://asmhentai.com/language/english/popular/?page=2"
		);
		assert_eq!(
			add_page_uri("https://asmhentai.com/search/?q=cat", 2),
			"https://asmhentai.com/search/?q=cat&page=2"
		);
		assert_eq!(
			build_query_string(&[String::from("big breasts")], "cat, girl"),
			"big+breasts,cat,girl"
		);
		assert_eq!(extract_gallery_id("/g/165159/"), Some(String::from("165159")));
		assert_eq!(
			extract_gallery_id("https://asmhentai.com/gallery/165159/1/"),
			Some(String::from("165159"))
		);
		assert_eq!(extract_gallery_id("165159"), Some(String::from("165159")));

		let now = 1_700_000_000_i64;
		assert_eq!(parse_relative_date("2 hours ago", now), Some(now - 7200));
		assert_eq!(parse_relative_date("yesterday", now), Some(now - (now % 86400) - 86400));

		let source = AsmHentai::new();
		assert_eq!(
			source
				.handle_deep_link(String::from("https://asmhentai.com/g/165159/"))
				.unwrap(),
			Some(DeepLinkResult::Manga {
				key: String::from("165159"),
			})
		);
		assert_eq!(
			source
				.handle_deep_link(String::from("https://asmhentai.com/gallery/165159/3/"))
				.unwrap(),
			Some(DeepLinkResult::Chapter {
				manga_key: String::from("165159"),
				key: String::from("165159"),
			})
		);
		assert_eq!(
			source
				.handle_deep_link(String::from("https://asmhentai.com/language/speechless/"))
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
		let source = AsmHentai::new();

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
			assert!(res.entries[0].url.as_deref().unwrap_or("").starts_with("https://asmhentai.com/g/"));
		}

		let text_search = source
			.get_search_manga_list(Some(String::from("cat")), 1, Vec::new())
			.expect("text search failed");
		assert!(!text_search.entries.is_empty());

		let id_search = source
			.get_search_manga_list(Some(String::from("165159")), 1, Vec::new())
			.expect("numeric ID search failed");
		assert_eq!(id_search.entries.len(), 1);
		assert_eq!(id_search.entries[0].key, "165159");

		let tag_search = source
			.get_search_manga_list(
				None,
				1,
				vec![FilterValue::MultiSelect {
					id: String::from("tags"),
					included: vec![String::from("big-breasts")],
					excluded: Vec::new(),
				}],
			)
			.expect("tag search failed");
		assert!(!tag_search.entries.is_empty());

		let artist_search = source
			.get_search_manga_list(
				None,
				1,
				vec![FilterValue::Text {
					id: String::from("artist"),
					value: String::from("takatsu"),
				}],
			)
			.expect("artist search failed");
		assert!(!artist_search.entries.is_empty());
	}

	#[aidoku_test]
	fn test_dynamic_filters() {
		let source = AsmHentai::new();
		let filters = source
			.get_dynamic_filters()
			.expect("get_dynamic_filters failed");
		assert_eq!(filters.len(), 1);
		match &filters[0].kind {
			aidoku::FilterKind::MultiSelect { options, ids, .. } => {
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
		let source = AsmHentai::new();
		let manga = Manga {
			key: String::from("165159"),
			..Default::default()
		};
		let updated = source
			.get_manga_update(manga, true, true)
			.expect("get_manga_update failed");
		assert!(!updated.title.is_empty());
		assert!(updated.cover.as_deref().unwrap_or("").starts_with("https://"));
		assert!(updated.description.is_some());
		assert!(!updated.tags.as_deref().unwrap_or(&[]).is_empty());
		assert_eq!(updated.status, MangaStatus::Completed);
		assert_eq!(updated.content_rating, ContentRating::NSFW);
		assert_eq!(updated.update_strategy, UpdateStrategy::Never);

		let chapters = updated.chapters.as_ref().expect("chapters missing");
		assert_eq!(chapters.len(), 1);
		assert_eq!(chapters[0].key, "165159");
		assert_eq!(
			chapters[0].url.as_deref(),
			Some("https://asmhentai.com/g/165159/")
		);
	}

	#[aidoku_test]
	fn test_page_list_and_image_fetch() {
		let source = AsmHentai::new();
		let manga = Manga {
			key: String::from("165159"),
			..Default::default()
		};
		let chapter = Chapter {
			key: String::from("165159"),
			..Default::default()
		};
		let pages = source
			.get_page_list(manga, chapter)
			.expect("get_page_list failed");
		assert!(
			pages.len() >= 200,
			"expected >= 200 pages from thumbs_loader, got {}",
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
		let source = AsmHentai::new();
		let home = source.get_home().expect("get_home failed");
		assert!(!home.components.is_empty());
		for comp in &home.components {
			if let HomeComponentValue::Scroller { entries, .. } = &comp.value {
				assert!(!entries.is_empty());
			}
		}
	}
}
