//! The page, as `build.rs` found it in `page/dist`.

use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};

struct File {
    path: &'static str,
    bytes: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/page.rs"));

const INDEX: &str = "index.html";

/// The file at `path`, `/` being the page itself.
pub(crate) fn answer(path: &str) -> Response {
    let path = match path.trim_start_matches('/') {
        "" => INDEX,
        path => path,
    };
    if FILES.is_empty() && path == INDEX {
        let why = "This llmlint-ui was built without its page. Its API is under /api. In a \
                   checkout, `bash scripts/nx run ui-explorer:build` makes the page for the \
                   next build.\n";
        return (StatusCode::NOT_FOUND, why).into_response();
    }
    let Some(file) = FILES.iter().find(|file| file.path == path) else {
        return (StatusCode::NOT_FOUND, "There is no such page\n").into_response();
    };
    // Vite names every other file for what it holds.
    let caching = match path == INDEX {
        true => "no-cache",
        false => "public, max-age=31536000, immutable",
    };
    let headers = [
        (header::CONTENT_TYPE, kind(path)),
        (header::CACHE_CONTROL, caching),
    ];
    (headers, file.bytes).into_response()
}

fn kind(path: &str) -> &'static str {
    match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("json") => "application/json",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    }
}
