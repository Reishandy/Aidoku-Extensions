use aidoku::alloc::{String, Vec};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct TrpcResponse<T> {
	pub result: TrpcResult<T>,
}

#[derive(Debug, Deserialize)]
pub struct TrpcResult<T> {
	pub data: TrpcData<T>,
}

#[derive(Debug, Deserialize)]
pub struct TrpcData<T> {
	pub json: T,
}

#[derive(Debug, Deserialize)]
pub struct SearchResultDto {
	pub hits: Vec<MangaDto>,
	#[serde(rename = "totalHits")]
	pub total_hits: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct MangaDto {
	pub id: i64,
	pub slug: String,
	pub title: String,
	pub synopsis: Option<String>,
	#[serde(rename = "coverUrl")]
	pub cover_url: Option<String>,
	pub status: Option<String>,
	pub genres: Option<Vec<String>>,
	pub authors: Option<Vec<String>>,
	pub artists: Option<Vec<String>>,
	#[serde(rename = "type")]
	pub kind: Option<String>,
	#[serde(rename = "contentRating")]
	pub content_rating: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ChapterDto {
	pub id: i64,
	pub number: f32,
	pub volume: Option<f32>,
	pub title: Option<String>,
	pub language: Option<String>,
	#[serde(rename = "createdAt")]
	pub created_at: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct GenreDto {
	pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct PageDto {
	#[serde(rename = "pageOrder")]
	pub page_order: i32,
	#[serde(rename = "webpUrl")]
	pub webp_url: String,
	#[serde(rename = "avifUrl")]
	pub avif_url: Option<String>,
}
