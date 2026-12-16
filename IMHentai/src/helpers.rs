use aidoku::{
	alloc::{String, Vec, format, string::ToString},
	helpers::uri::encode_uri_component,
	imports::html::Element,
};

pub const BASE_URL: &str = "https://imhentai.xxx";

/// `(iso_code, path_name, query_param)`
pub const ALL_LANGUAGES: [(&str, &str, &str); 7] = [
	("en", "english", "en"),
	("ja", "japanese", "jp"),
	("es", "spanish", "es"),
	("fr", "french", "fr"),
	("ko", "korean", "kr"),
	("de", "german", "de"),
	("ru", "russian", "ru"),
];

pub const ALL_CATEGORIES: [&str; 6] = ["m", "d", "w", "i", "a", "g"];
pub const SORT_PARAMS: [&str; 4] = ["pp", "lt", "dl", "tr"];

/// Normalize a potentially relative or protocol-relative URL into an HTTPS URL.
pub fn normalize_url(raw: &str) -> Option<String> {
	let trimmed = raw.trim();
	if trimmed.is_empty() || trimmed.starts_with("data:") {
		return None;
	}
	if trimmed.starts_with("//") {
		Some(format!("https:{trimmed}"))
	} else if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
		Some(trimmed.to_string())
	} else if trimmed.starts_with('/') {
		Some(format!("{BASE_URL}{trimmed}"))
	} else {
		Some(format!("{BASE_URL}/{trimmed}"))
	}
}

/// Extract the real image URL from lazy-loading or standard image attributes.
pub fn extract_img_url(el: &Element) -> Option<String> {
	for attr in ["data-cfsrc", "data-src", "data-lazy-src"] {
		if let Some(val) = el.attr(attr) {
			if let Some(url) = normalize_url(&val) {
				return Some(url);
			}
		}
	}
	if let Some(srcset) = el.attr("srcset") {
		if let Some(first) = srcset.split_whitespace().next() {
			if let Some(url) = normalize_url(first) {
				return Some(url);
			}
		}
	}
	if let Some(src) = el.attr("src") {
		if let Some(url) = normalize_url(&src) {
			return Some(url);
		}
	}
	None
}

/// Decode common named and numeric HTML entities once (used for double-encoded IMHentai titles).
pub fn unescape_html_entities(input: &str) -> String {
	if !input.contains('&') {
		return input.to_string();
	}

	let mut out = String::with_capacity(input.len());
	let mut rest = input;
	while let Some(amp) = rest.find('&') {
		out.push_str(&rest[..amp]);
		let after_amp = &rest[amp..];
		if let Some(semi) = after_amp[1..].find(';').filter(|&len| len > 0 && len <= 12) {
			let entity = &after_amp[1..1 + semi];
			let decoded = if let Some(hex) = entity
				.strip_prefix("#x")
				.or_else(|| entity.strip_prefix("#X"))
			{
				u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
			} else if let Some(dec) = entity.strip_prefix('#') {
				dec.parse::<u32>().ok().and_then(char::from_u32)
			} else {
				match entity {
					"amp" => Some('&'),
					"lt" => Some('<'),
					"gt" => Some('>'),
					"quot" => Some('"'),
					"apos" => Some('\''),
					"nbsp" => Some(' '),
					_ => None,
				}
			};
			if let Some(ch) = decoded {
				out.push(ch);
				rest = &after_amp[1 + semi + 1..];
				continue;
			}
		}
		out.push('&');
		rest = &after_amp[1..];
	}
	out.push_str(rest);
	out
}

/// Strip bracketed/parenthesized/braced metadata segments from a gallery title.
pub fn shorten_title(title: &str) -> String {
	let mut out = String::with_capacity(title.len());
	let mut chars = title.chars().peekable();
	while let Some(c) = chars.next() {
		let close = match c {
			'[' => Some(']'),
			'(' => Some(')'),
			'{' => Some('}'),
			_ => None,
		};
		if let Some(target) = close {
			for next in chars.by_ref() {
				if next == target {
					break;
				}
			}
		} else {
			out.push(c);
		}
	}

	let collapsed = out.split_whitespace().collect::<Vec<_>>().join(" ");
	if collapsed.is_empty() {
		title.trim().to_string()
	} else {
		collapsed
	}
}

/// Convert a thumbnail URL (`.../<n>t.<ext>`) into the full-size image URL (`.../<n>.<ext>`).
pub fn thumbnail_to_full(url: &str) -> String {
	let last_slash = url.rfind('/');
	let last_dot = url.rfind('.');
	if let Some(dot) = last_dot {
		let after_slash = last_slash.map_or(true, |s| dot > s);
		if after_slash && dot > 0 && url.as_bytes()[dot - 1] == b't' {
			let mut full = String::with_capacity(url.len() - 1);
			full.push_str(&url[..dot - 1]);
			full.push_str(&url[dot..]);
			return full;
		}
	}
	url.to_string()
}

/// Append a `page` query parameter matching GalleryAdults' `addPageUri`.
pub fn add_page_uri(url: &str, page: i32) -> String {
	let trimmed = url.trim_end_matches('/');
	if trimmed.contains('?') {
		format!("{trimmed}&page={page}")
	} else {
		format!("{trimmed}/?page={page}")
	}
}

/// Build an IMHentai intermediate search query string with `+` between words and `,` between terms.
pub fn build_query_string(tags: &[String], query: &str) -> String {
	let mut terms: Vec<String> = Vec::new();
	for item in tags.iter().map(String::as_str).chain(core::iter::once(query)) {
		if item.trim().is_empty() {
			continue;
		}
		for part in item.split(',') {
			let encoded_words: Vec<String> = part
				.split_whitespace()
				.filter(|w| !w.is_empty())
				.map(encode_uri_component)
				.collect();
			if !encoded_words.is_empty() {
				terms.push(encoded_words.join("+"));
			}
		}
	}
	terms.join(",")
}

/// Format a single tag term for IMHentai advanced search (`%2Btag:%22...%22` or `-tag:%22...%22`).
pub fn format_advanced_tag(prefix: &str, tag: &str) -> Option<String> {
	let encoded_words: Vec<String> = tag
		.trim()
		.trim_matches('"')
		.split_whitespace()
		.filter(|w| !w.is_empty())
		.map(encode_uri_component)
		.collect();
	if encoded_words.is_empty() {
		return None;
	}
	let joined = encoded_words.join("+");
	Some(format!("{prefix}tag:%22{joined}%22"))
}

/// Parse a comma-separated advanced filter input (with optional leading `-`) into `advsearch` key tokens.
pub fn build_advanced_search_terms(key: &str, raw: &str) -> Vec<String> {
	let mut terms = Vec::new();
	for part in raw.split(',') {
		let trimmed = part.trim();
		if trimmed.is_empty() {
			continue;
		}
		let (prefix, rest) = if let Some(stripped) = trimmed.strip_prefix('-') {
			("-", stripped.trim())
		} else {
			("%2B", trimmed)
		};
		let unquoted = rest.trim_matches('"').trim();
		let encoded_words: Vec<String> = unquoted
			.split_whitespace()
			.filter(|w| !w.is_empty())
			.map(encode_uri_component)
			.collect();
		if !encoded_words.is_empty() {
			let joined = encoded_words.join("+");
			terms.push(format!("{prefix}{key}:%22{joined}%22"));
		}
	}
	terms
}

/// Extract a numeric gallery ID from a URL path, full URL, or bare digit string.
pub fn extract_gallery_id(input: &str) -> Option<String> {
	let trimmed = input.trim();
	if trimmed.is_empty() {
		return None;
	}
	if trimmed.chars().all(|c| c.is_ascii_digit()) {
		return Some(trimmed.to_string());
	}

	let without_query = trimmed.split(['?', '#']).next().unwrap_or(trimmed);
	let path = without_query
		.strip_prefix("https://")
		.or_else(|| without_query.strip_prefix("http://"))
		.map(|rest| rest.find('/').map_or("", |i| &rest[i..]))
		.unwrap_or(without_query);

	let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
	for pair in segments.windows(2) {
		if matches!(pair[0], "gallery" | "view" | "g")
			&& !pair[1].is_empty()
			&& pair[1].chars().all(|c| c.is_ascii_digit())
		{
			return Some(pair[1].to_string());
		}
	}
	None
}

/// Map an ISO 639-1 language code to IMHentai's language path segment.
pub fn map_lang_code(code: &str) -> Option<&'static str> {
	let lower = code.trim().to_ascii_lowercase();
	ALL_LANGUAGES
		.iter()
		.find(|(iso, _, _)| *iso == lower)
		.map(|(_, path, _)| *path)
}

/// Map an IMHentai language name to an ISO 639-1 language code.
pub fn map_lang_name_to_code(name: &str) -> Option<&'static str> {
	let lower = name.trim().to_ascii_lowercase();
	ALL_LANGUAGES
		.iter()
		.find(|(_, path, _)| *path == lower)
		.map(|(iso, _, _)| *iso)
}

/// Parse a relative date string (`today`, `yesterday`, `Posted: N years ago`, etc.) into Unix seconds.
pub fn parse_relative_date(text: &str, now: i64) -> Option<i64> {
	let mut lower = text.trim().to_ascii_lowercase();
	if let Some(rest) = lower.strip_prefix("posted:") {
		lower = rest.trim().to_string();
	}
	if lower.is_empty() {
		return None;
	}
	if lower.starts_with("today") || lower.starts_with("just now") {
		return Some(now - (now.rem_euclid(86_400)));
	}
	if lower.starts_with("yesterday") {
		return Some(now - (now.rem_euclid(86_400)) - 86_400);
	}
	if lower.ends_with("ago") {
		let count = lower.split_whitespace().find_map(|tok| {
			if tok == "a" || tok == "an" || tok == "one" {
				Some(1_i64)
			} else {
				tok.parse::<i64>().ok()
			}
		})?;
		let unit_seconds = if lower.contains("second") {
			1
		} else if lower.contains("minute") || lower.contains("min") {
			60
		} else if lower.contains("hour") {
			3_600
		} else if lower.contains("day") {
			86_400
		} else if lower.contains("week") {
			7 * 86_400
		} else if lower.contains("month") {
			30 * 86_400
		} else if lower.contains("year") {
			365 * 86_400
		} else {
			return None;
		};
		return Some(now - count * unit_seconds);
	}
	None
}
