use aidoku::alloc::{String, string::ToString};
use aidoku::prelude::format;

/// Extracts the `__st=...` cookie pair from a `Set-Cookie` header string.
pub fn extract_st_cookie(set_cookie: &str) -> Option<String> {
	if let Some(idx) = set_cookie.find("__st=") {
		let rest = &set_cookie[idx..];
		let end = rest.find([';', ',']).unwrap_or(rest.len());
		let pair = rest[..end].trim();
		if pair.len() > "__st=".len() {
			return Some(pair.to_string());
		}
	}
	None
}

/// Formats a chapter number without trailing `.0` for whole numbers.
pub fn format_chapter_number(number: f32) -> String {
	if (number - (number as i64 as f32)).abs() < f32::EPSILON {
		format!("{}", number as i64)
	} else {
		format!("{number}")
	}
}

/// Parses an ISO-8601 UTC timestamp (`YYYY-MM-DDTHH:MM:SS(.fff)Z`) into Unix seconds.
pub fn parse_iso8601_utc(input: &str) -> Option<i64> {
	let date_part = input.get(0..10)?;
	let mut date_parts = date_part.split('-');
	let year: i64 = date_parts.next()?.parse().ok()?;
	let month: i64 = date_parts.next()?.parse().ok()?;
	let day: i64 = date_parts.next()?.parse().ok()?;

	if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
		return None;
	}

	let (hour, minute, second) = if input.len() >= 19 && input.as_bytes().get(10) == Some(&b'T') {
		let time_part = input.get(11..19)?;
		let mut time_parts = time_part.split(':');
		let h: i64 = time_parts.next()?.parse().ok()?;
		let m: i64 = time_parts.next()?.parse().ok()?;
		let s: i64 = time_parts.next()?.parse().ok()?;
		if h > 23 || m > 59 || s > 59 {
			return None;
		}
		(h, m, s)
	} else {
		(0, 0, 0)
	};

	let days = days_from_civil(year, month, day);
	Some(days * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// Howard Hinnant's `days_from_civil` algorithm (days since 1970-01-01).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
	let y = year - if month <= 2 { 1 } else { 0 };
	let era = if y >= 0 { y } else { y - 399 } / 400;
	let yoe = y - era * 400;
	let m_adj = month + if month > 2 { -3 } else { 9 };
	let doy = (153 * m_adj + 2) / 5 + day - 1;
	let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
	era * 146_097 + doe - 719_468
}

const BRACKET_PAIRS: &[(&str, &str)] = &[
	("(", ")"),
	("{", "}"),
	("[", "]"),
	("«", "»"),
	("〘", "〙"),
	("「", "」"),
	("『", "』"),
	("≪", "≫"),
	("﹛", "﹜"),
	("〖", "〗"),
	("𖤍", "𖤍"),
	("《", "》"),
	("⌜", "⌝"),
	("⟨", "⟩"),
];

/// Strips leading and trailing version-tag brackets (e.g. `(Official)`, `[Uncensored]`)
/// and trailing `/ Official` suffixes from a manga title.
pub fn clean_title(title: &str) -> String {
	let mut s = title.trim();

	loop {
		let before = s;

		// Strip leading paired bracket group(s)
		'leading: for &(open, close) in BRACKET_PAIRS {
			if let Some(rest) = s.strip_prefix(open) {
				if let Some(end_idx) = rest.find(close) {
					s = rest[end_idx + close.len()..].trim();
					break 'leading;
				}
			}
		}

		// Strip trailing `/ Official` (case-insensitive)
		if let Some(slash_idx) = s.rfind('/') {
			if s[slash_idx + 1..].trim().eq_ignore_ascii_case("official") {
				s = s[..slash_idx].trim();
			}
		}

		// Strip trailing paired bracket group(s)
		'trailing: for &(open, close) in BRACKET_PAIRS {
			if let Some(without_close) = s.strip_suffix(close) {
				if let Some(open_idx) = without_close.rfind(open) {
					let inner = &without_close[open_idx + open.len()..];
					if !inner.contains(close) {
						s = without_close[..open_idx].trim();
						break 'trailing;
					}
				}
			}
		}

		if s == before {
			break;
		}
	}

	s.trim().to_string()
}
