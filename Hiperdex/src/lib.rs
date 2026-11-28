#![no_std]
mod helpers;
mod models;

use aidoku::{
	Chapter, ContentRating, DeepLinkHandler, DeepLinkResult, DynamicFilters, Filter, FilterValue,
	HashMap, Home, HomeComponent, HomeComponentValue, HomeLayout, ImageRequestProvider, Link,
	Listing, ListingKind, ListingProvider, Manga, MangaPageResult, MangaStatus, MultiSelectFilter,
	Page, PageContent, PageContext, Result, Source, Viewer,
	alloc::{String, Vec, string::ToString, vec},
	helpers::uri::encode_uri_component,
	imports::{
		defaults::defaults_get,
		net::{Request, TimeUnit, set_rate_limit},
	},
	prelude::*,
};
use core::cell::RefCell;
use helpers::{clean_title, extract_st_cookie, format_chapter_number, parse_iso8601_utc};
use models::{ChapterDto, GenreDto, MangaDto, PageDto, SearchResultDto, TrpcResponse};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

const BASE_URL: &str = "https://hiperdex.tv";
const CFG_AUTH: &str = "yceqt7qgu004";
const USER_AGENT: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";
const PAGE_LIMIT: i32 = 30;
const HOME_LIMIT: i32 = 12;

const SORT_OPTIONS: &[&str] = &[
	"relevance",
	"popular",
	"score",
	"recent",
	"newest",
	"oldest",
	"alphabetical",
];

struct Hiperdex {
	session_cookie: RefCell<Option<String>>,
	series_ids: RefCell<HashMap<String, i64>>,
}

impl Hiperdex {
	fn fetch_session_cookie(&self) -> Result<()> {
		let resp = Request::get(BASE_URL)?
			.header("User-Agent", USER_AGENT)
			.header(
				"Accept",
				"text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
			)
			.header("x-cfg-auth", CFG_AUTH)
			.send()?;

		if let Some(set_cookie) = resp.get_header("Set-Cookie") {
			if let Some(st_cookie) = extract_st_cookie(&set_cookie) {
				*self.session_cookie.borrow_mut() = Some(st_cookie);
			}
		}
		Ok(())
	}

	fn send_trpc_request(&self, url: &str) -> Result<aidoku::imports::net::Response> {
		let mut req = Request::get(url)?
			.header("User-Agent", USER_AGENT)
			.header("Accept", "*/*")
			.header("Referer", "https://hiperdex.tv/")
			.header("x-cfg-auth", CFG_AUTH);
		if let Some(cookie) = self.session_cookie.borrow().as_deref() {
			req.set_header("Cookie", cookie);
		}
		req.send().map_err(Into::into)
	}

	fn trpc_get<T: DeserializeOwned>(&self, procedure: &str, input: Option<Value>) -> Result<T> {
		let url = match input {
			Some(val) => {
				let encoded = encode_uri_component(json!({ "json": val }).to_string());
				format!("{BASE_URL}/api/trpc/{procedure}?input={encoded}")
			}
			None => format!("{BASE_URL}/api/trpc/{procedure}"),
		};

		let mut resp = self.send_trpc_request(&url)?;
		if resp.status_code() == 401 {
			self.fetch_session_cookie()?;
			resp = self.send_trpc_request(&url)?;
		}

		let status = resp.status_code();
		if !(200..300).contains(&status) {
			bail!("HTTP {status} from {procedure}");
		}

		let wrapped: TrpcResponse<T> = resp.get_json_owned()?;
		Ok(wrapped.result.data.json)
	}

	fn should_clean_browsing() -> bool {
		let remove_version = defaults_get::<bool>("removeTitleVersion").unwrap_or(false);
		let skip_browsing = defaults_get::<bool>("noRemoveTitleBrowsing").unwrap_or(false);
		remove_version && !skip_browsing
	}

	fn should_clean_details() -> bool {
		defaults_get::<bool>("removeTitleVersion").unwrap_or(false)
	}

	fn map_status(status: Option<&str>) -> MangaStatus {
		match status.map(|s| s.to_ascii_lowercase()).as_deref() {
			Some("ongoing") => MangaStatus::Ongoing,
			Some("completed") => MangaStatus::Completed,
			Some("hiatus") => MangaStatus::Hiatus,
			Some("cancelled") => MangaStatus::Cancelled,
			_ => MangaStatus::Unknown,
		}
	}

	fn map_content_rating(rating: Option<&str>) -> ContentRating {
		match rating.map(|s| s.to_ascii_lowercase()).as_deref() {
			Some("safe") => ContentRating::Safe,
			Some("suggestive") => ContentRating::Suggestive,
			Some("erotica") | Some("pornographic") => ContentRating::NSFW,
			_ => ContentRating::Unknown,
		}
	}

	fn map_viewer(kind: Option<&str>) -> Viewer {
		match kind.map(|s| s.to_ascii_lowercase()).as_deref() {
			Some("manga") => Viewer::RightToLeft,
			Some("manhwa") | Some("manhua") | Some("webtoon") => Viewer::Webtoon,
			_ => Viewer::Unknown,
		}
	}

	fn dto_to_manga(&self, dto: MangaDto, clean_for_details: bool) -> Manga {
		self.series_ids.borrow_mut().insert(dto.slug.clone(), dto.id);

		let raw_title = dto.title.trim().to_string();
		let (title, description) = if clean_for_details && Self::should_clean_details() {
			let cleaned = clean_title(&raw_title);
			if !cleaned.is_empty() && cleaned != raw_title {
				let desc = match dto.synopsis {
					Some(syn) if !syn.trim().is_empty() => format!("{raw_title}\n\n{syn}"),
					_ => raw_title.clone(),
				};
				(cleaned, Some(desc))
			} else {
				(raw_title, dto.synopsis)
			}
		} else if !clean_for_details && Self::should_clean_browsing() {
			let cleaned = clean_title(&raw_title);
			let final_title = if cleaned.is_empty() { raw_title } else { cleaned };
			(final_title, dto.synopsis)
		} else {
			(raw_title, dto.synopsis)
		};

		Manga {
			key: dto.slug.clone(),
			title,
			cover: dto.cover_url,
			artists: dto.artists,
			authors: dto.authors,
			description,
			url: Some(format!("{BASE_URL}/manga/{}", dto.slug)),
			tags: dto.genres,
			status: Self::map_status(dto.status.as_deref()),
			content_rating: Self::map_content_rating(dto.content_rating.as_deref()),
			viewer: Self::map_viewer(dto.kind.as_deref()),
			..Default::default()
		}
	}

	fn search_with_sort(
		&self,
		query: Option<String>,
		page: i32,
		sort: &str,
		filters: Vec<FilterValue>,
		limit: i32,
	) -> Result<MangaPageResult> {
		let q = query.unwrap_or_default();
		let mut selected_sort = sort.to_string();
		let mut filter_obj = Map::new();
		let mut genres: Vec<String> = Vec::new();

		for filter in filters {
			match filter {
				FilterValue::Sort { id, index, .. } if id == "sort" => {
					if let Some(&opt) = SORT_OPTIONS.get(index.max(0) as usize) {
						selected_sort = opt.to_string();
					}
				}
				FilterValue::Select { id, value } => {
					if value.is_empty() {
						continue;
					}
					if id == "genre" {
						genres.push(value);
					} else if id == "contentRating" || id == "type" || id == "status" {
						filter_obj.insert(id, Value::String(value));
					}
				}
				FilterValue::MultiSelect { id, included, .. }
					if id == "genres" || id == "genre" =>
				{
					genres.extend(included);
				}
				_ => {}
			}
		}

		if !genres.is_empty() {
			filter_obj.insert(
				"genres".into(),
				Value::Array(genres.into_iter().map(Value::String).collect()),
			);
		}

		let max_rating =
			defaults_get::<String>("maxRating").unwrap_or_else(|| String::from("pornographic"));
		let offset = (page - 1).max(0) * limit;

		let input = json!({
			"q": q,
			"sort": selected_sort,
			"filters": Value::Object(filter_obj),
			"limit": limit,
			"offset": offset,
			"maxRating": max_rating,
		});

		let result: SearchResultDto = self.trpc_get("search.query", Some(input))?;
		let count = result.hits.len() as i32;
		let has_next_page = match result.total_hits {
			Some(total) => count > 0 && (offset + count) < total,
			None => count >= limit,
		};

		let entries = result
			.hits
			.into_iter()
			.map(|dto| self.dto_to_manga(dto, false))
			.collect();

		Ok(MangaPageResult {
			entries,
			has_next_page,
		})
	}

	fn fetch_manga_dto_by_slug(&self, slug: &str) -> Result<MangaDto> {
		let dto: Option<MangaDto> =
			self.trpc_get("series.bySlugWithGenres", Some(json!({ "slug": slug })))?;
		dto.ok_or_else(|| error!("Manga not found: {slug}"))
	}

	fn fetch_chapters_by_id(&self, series_id: i64, slug: &str) -> Result<Vec<Chapter>> {
		let dtos: Option<Vec<ChapterDto>> =
			self.trpc_get("series.chapters", Some(json!({ "seriesId": series_id })))?;
		let dtos = dtos.unwrap_or_default();

		Ok(dtos
			.into_iter()
			.map(|dto| {
				let num_str = format_chapter_number(dto.number);
				let clean_chap_title = dto
					.title
					.map(|t| t.trim().to_string())
					.filter(|t| !t.is_empty());

				Chapter {
					key: dto.id.to_string(),
					title: clean_chap_title,
					chapter_number: Some(dto.number),
					volume_number: dto.volume,
					date_uploaded: dto.created_at.as_deref().and_then(parse_iso8601_utc),
					url: Some(format!("{BASE_URL}/manga/{slug}/{num_str}")),
					language: dto.language.or_else(|| Some(String::from("en"))),
					..Default::default()
				}
			})
			.collect())
	}
}

impl Source for Hiperdex {
	fn new() -> Self {
		set_rate_limit(3, 1, TimeUnit::Seconds);
		Self {
			session_cookie: RefCell::new(None),
			series_ids: RefCell::new(HashMap::new()),
		}
	}

	fn get_search_manga_list(
		&self,
		query: Option<String>,
		page: i32,
		filters: Vec<FilterValue>,
	) -> Result<MangaPageResult> {
		let default_sort = if query.as_deref().unwrap_or("").is_empty() {
			"popular"
		} else {
			"relevance"
		};
		self.search_with_sort(query, page, default_sort, filters, PAGE_LIMIT)
	}

	fn get_manga_update(
		&self,
		mut manga: Manga,
		needs_details: bool,
		needs_chapters: bool,
	) -> Result<Manga> {
		let slug = manga.key.clone();

		if needs_details {
			let dto = self.fetch_manga_dto_by_slug(&slug)?;
			manga.copy_from(self.dto_to_manga(dto, true));
		}

		if needs_chapters {
			let cached_id = self.series_ids.borrow().get(&slug).copied();
			let series_id = match cached_id {
				Some(id) => id,
				None => {
					let dto = self.fetch_manga_dto_by_slug(&slug)?;
					let id = dto.id;
					self.series_ids.borrow_mut().insert(slug.clone(), id);
					id
				}
			};
			manga.chapters = Some(self.fetch_chapters_by_id(series_id, &slug)?);
		}

		Ok(manga)
	}

	fn get_page_list(&self, manga: Manga, chapter: Chapter) -> Result<Vec<Page>> {
		// Only treat `chapter.key` as a numeric `chapterId` when the chapter came from
		// `get_manga_update` (which always sets `chapter_number`), not from a deep link.
		let chapter_id = if chapter.chapter_number.is_some() {
			chapter.key.parse::<i64>().ok()
		} else {
			None
		};

		let chapter_number = chapter
			.chapter_number
			.or_else(|| {
				chapter
					.key
					.strip_prefix("chapter-")
					.unwrap_or(&chapter.key)
					.parse::<f32>()
					.ok()
			})
			.or_else(|| {
				chapter
					.url
					.as_deref()
					.and_then(|u| u.trim_end_matches('/').rsplit('/').next())
					.and_then(|seg| seg.strip_prefix("chapter-").unwrap_or(seg).parse::<f32>().ok())
			})
			.unwrap_or(1.0);

		let num_json = if (chapter_number - (chapter_number as i64 as f32)).abs() < f32::EPSILON {
			json!(chapter_number as i64)
		} else {
			json!(chapter_number)
		};

		let mut input = Map::new();
		input.insert("seriesSlug".into(), Value::String(manga.key));
		input.insert("chapterNumber".into(), num_json);
		if let Some(id) = chapter_id {
			input.insert("chapterId".into(), json!(id));
		}

		let mut pages: Vec<PageDto> = self
			.trpc_get::<Option<Vec<PageDto>>>("reader.chapterPages", Some(Value::Object(input)))?
			.unwrap_or_default();

		pages.sort_by_key(|p| p.page_order);

		Ok(pages
			.into_iter()
			.map(|p| {
				let url = p
					.avif_url
					.filter(|u| !u.is_empty())
					.unwrap_or(p.webp_url);
				Page {
					content: PageContent::url(url),
					..Default::default()
				}
			})
			.collect())
	}
}

impl ListingProvider for Hiperdex {
	fn get_manga_list(&self, listing: Listing, page: i32) -> Result<MangaPageResult> {
		let sort = match listing.id.as_str() {
			"popular" | "recent" | "score" | "newest" | "oldest" | "alphabetical" => {
				listing.id.as_str()
			}
			_ => "popular",
		};
		self.search_with_sort(None, page, sort, Vec::new(), PAGE_LIMIT)
	}
}

impl Home for Hiperdex {
	fn get_home(&self) -> Result<HomeLayout> {
		let popular = self
			.search_with_sort(None, 1, "popular", Vec::new(), HOME_LIMIT)?
			.entries;
		let recent = self
			.search_with_sort(None, 1, "recent", Vec::new(), HOME_LIMIT)?
			.entries;
		let score = self
			.search_with_sort(None, 1, "score", Vec::new(), HOME_LIMIT)?
			.entries;
		let newest = self
			.search_with_sort(None, 1, "newest", Vec::new(), HOME_LIMIT)?
			.entries;

		let mut components = Vec::new();

		if !popular.is_empty() {
			components.push(HomeComponent {
				title: Some(String::from("Popular")),
				subtitle: None,
				value: HomeComponentValue::BigScroller {
					entries: popular,
					auto_scroll_interval: Some(8.0),
				},
			});
		}

		let scroller_sections = [
			("recent", "Latest", "Latest Updates", recent),
			("score", "Top Rated", "Top Rated", score),
			("newest", "Newest", "Newest", newest),
		];

		for (id, listing_name, title, entries) in scroller_sections {
			if !entries.is_empty() {
				components.push(HomeComponent {
					title: Some(String::from(title)),
					subtitle: None,
					value: HomeComponentValue::Scroller {
						entries: entries.into_iter().map(Link::from).collect(),
						listing: Some(Listing {
							id: String::from(id),
							name: String::from(listing_name),
							kind: ListingKind::Default,
						}),
					},
				});
			}
		}

		Ok(HomeLayout { components })
	}
}

impl DynamicFilters for Hiperdex {
	fn get_dynamic_filters(&self) -> Result<Vec<Filter>> {
		let genres: Vec<GenreDto> = self.trpc_get("search.genres", None)?;
		let options: Vec<_> = genres.into_iter().map(|g| g.name.into()).collect();

		if options.is_empty() {
			return Ok(Vec::new());
		}

		Ok(vec![
			MultiSelectFilter {
				id: "genres".into(),
				title: Some("Genres".into()),
				is_genre: true,
				can_exclude: false,
				uses_tag_style: true,
				options,
				..Default::default()
			}
			.into(),
		])
	}
}

impl ImageRequestProvider for Hiperdex {
	fn get_image_request(&self, url: String, _context: Option<PageContext>) -> Result<Request> {
		Ok(Request::get(url)?
			.header("Referer", "https://hiperdex.tv/")
			.header("User-Agent", USER_AGENT))
	}
}

impl DeepLinkHandler for Hiperdex {
	fn handle_deep_link(&self, url: String) -> Result<Option<DeepLinkResult>> {
		let stripped = url
			.strip_prefix("https://hiperdex.tv")
			.or_else(|| url.strip_prefix("http://hiperdex.tv"))
			.unwrap_or(&url);
		let path = stripped.split(['?', '#']).next().unwrap_or("");
		let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

		match segments.as_slice() {
			["manga", slug] => Ok(Some(DeepLinkResult::Manga {
				key: (*slug).into(),
			})),
			["manga", slug, chapter] => Ok(Some(DeepLinkResult::Chapter {
				manga_key: (*slug).into(),
				key: (*chapter).into(),
			})),
			_ => Ok(None),
		}
	}
}

register_source!(
	Hiperdex,
	ListingProvider,
	Home,
	DynamicFilters,
	ImageRequestProvider,
	DeepLinkHandler
);

#[cfg(test)]
mod test {
	use super::*;
	use aidoku_test::aidoku_test;

	#[aidoku_test]
	fn test_helpers_unit() {
		assert_eq!(
			extract_st_cookie("__st=abc123; Max-Age=259200; Path=/; Expires=Tue, 01 Dec 2026 23:23:25 GMT; HttpOnly"),
			Some(String::from("__st=abc123"))
		);
		assert_eq!(
			parse_iso8601_utc("2026-02-28T05:10:08.000Z"),
			Some(1772255408)
		);
		assert_eq!(format_chapter_number(120.0), "120");
		assert_eq!(format_chapter_number(12.5), "12.5");
		assert_eq!(
			clean_title("[Uncensored] My Title (Official)"),
			"My Title"
		);
		assert_eq!(clean_title("My Title / Official"), "My Title");
	}

	#[aidoku_test]
	fn test_deep_link() {
		let source = Hiperdex::new();
		assert_eq!(
			source
				.handle_deep_link(String::from("https://hiperdex.tv/manga/my-slug"))
				.unwrap(),
			Some(DeepLinkResult::Manga {
				key: String::from("my-slug"),
			})
		);
		assert_eq!(
			source
				.handle_deep_link(String::from("https://hiperdex.tv/manga/my-slug/12?foo=bar"))
				.unwrap(),
			Some(DeepLinkResult::Chapter {
				manga_key: String::from("my-slug"),
				key: String::from("12"),
			})
		);
		assert_eq!(
			source
				.handle_deep_link(String::from("https://hiperdex.tv/"))
				.unwrap(),
			None
		);
	}

	#[aidoku_test]
	fn test_search_and_listing() {
		let source = Hiperdex::new();
		let popular = source
			.get_manga_list(
				Listing {
					id: String::from("popular"),
					name: String::from("Popular"),
					kind: ListingKind::Default,
				},
				1,
			)
			.expect("popular listing failed");
		assert!(!popular.entries.is_empty());
		assert!(popular.has_next_page);
		for entry in &popular.entries {
			assert!(!entry.key.is_empty());
			assert!(!entry.title.is_empty());
			assert!(entry.url.as_deref().unwrap_or("").starts_with("https://hiperdex.tv/manga/"));
		}

		let search = source
			.get_search_manga_list(
				Some(String::from("Room")),
				1,
				vec![FilterValue::Select {
					id: String::from("type"),
					value: String::from("manhwa"),
				}],
			)
			.expect("search failed");
		assert!(!search.entries.is_empty());
		assert!(!search.entries[0].title.is_empty());
	}

	#[aidoku_test]
	fn test_dynamic_filters() {
		let source = Hiperdex::new();
		let filters = source
			.get_dynamic_filters()
			.expect("dynamic filters failed");
		assert_eq!(filters.len(), 1);
		match &filters[0].kind {
			aidoku::FilterKind::MultiSelect { options, .. } => {
				assert!(!options.is_empty());
			}
			other => panic!("unexpected filter kind: {other:?}"),
		}
	}

	#[aidoku_test]
	fn test_manga_details_and_chapters() {
		let source = Hiperdex::new();
		let popular = source
			.get_manga_list(
				Listing {
					id: String::from("popular"),
					name: String::from("Popular"),
					kind: ListingKind::Default,
				},
				1,
			)
			.expect("popular listing failed");
		let first = popular.entries.into_iter().next().expect("no entries");

		let updated = source
			.get_manga_update(first.clone(), true, true)
			.expect("get_manga_update failed");
		assert!(!updated.title.is_empty());
		assert!(updated.cover.is_some());
		assert!(updated.description.is_some());
		assert_ne!(updated.status, MangaStatus::Unknown);
		let chapters = updated.chapters.as_ref().expect("chapters missing");
		assert!(!chapters.is_empty());
		assert!(chapters[0].chapter_number.is_some());
		assert!(chapters[0].date_uploaded.is_some());
		assert!(chapters[0]
			.url
			.as_deref()
			.unwrap_or("")
			.starts_with("https://hiperdex.tv/manga/"));

		// Also verify cold-cache chapter fetch (needs_details = false, fresh Hiperdex instance)
		let fresh_source = Hiperdex::new();
		let fresh_manga = Manga {
			key: first.key,
			..Default::default()
		};
		let chapters_only = fresh_source
			.get_manga_update(fresh_manga, false, true)
			.expect("cold-cache chapter fetch failed");
		assert!(!chapters_only.chapters.unwrap_or_default().is_empty());
	}

	#[aidoku_test]
	fn test_page_list_and_image_request() {
		let source = Hiperdex::new();
		let popular = source
			.get_manga_list(
				Listing {
					id: String::from("popular"),
					name: String::from("Popular"),
					kind: ListingKind::Default,
				},
				1,
			)
			.expect("popular listing failed");
		let first = popular.entries.into_iter().next().expect("no entries");
		let updated = source
			.get_manga_update(first.clone(), false, true)
			.expect("chapters failed");
		let chapter = updated
			.chapters
			.and_then(|c| c.into_iter().last())
			.expect("no chapters");

		let pages = source
			.get_page_list(first, chapter)
			.expect("get_page_list failed");
		assert!(!pages.is_empty());

		let first_url = match &pages[0].content {
			PageContent::Url(url, _) => url.clone(),
			other => panic!("unexpected page content: {other:?}"),
		};
		assert!(first_url.starts_with("https://"));

		let img_resp = source
			.get_image_request(first_url, None)
			.expect("get_image_request failed")
			.send()
			.expect("image request send failed");
		assert_eq!(img_resp.status_code(), 200);
	}

	#[aidoku_test]
	fn test_home() {
		let source = Hiperdex::new();
		let home = source.get_home().expect("get_home failed");
		assert!(!home.components.is_empty());
	}
}
