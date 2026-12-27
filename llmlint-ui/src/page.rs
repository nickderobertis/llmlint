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
    among(FILES, path)
}

fn among(files: &[File], path: &str) -> Response {
    let path = match path.trim_start_matches('/') {
        "" => INDEX,
        path => path,
    };
    if files.is_empty() && path == INDEX {
        let why = "This llmlint-ui was built without its page. Its API is under /api. In a \
                   checkout, `bash scripts/nx run ui-explorer:build` makes the page for the \
                   next build.\n";
        return (StatusCode::NOT_FOUND, why).into_response();
    }
    let Some(file) = files.iter().find(|file| file.path == path) else {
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

#[cfg(test)]
mod tests {
    use super::*;

    const BUILT: &[File] = &[
        File {
            path: "index.html",
            bytes: b"<title>llmlint</title>",
        },
        File {
            path: "assets/index-1a2b.js",
            bytes: b"draw()",
        },
    ];

    async fn read(response: Response) -> (StatusCode, String, String) {
        let caching = response.headers().get(header::CACHE_CONTROL).cloned();
        let caching = caching.map_or(String::new(), |c| c.to_str().unwrap().to_string());
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), 10_000).await;
        let body = String::from_utf8(body.unwrap().to_vec()).unwrap();
        (status, caching, body)
    }

    #[tokio::test]
    async fn the_page_is_asked_for_again_and_what_it_names_is_kept() {
        for path in ["/", "/index.html"] {
            let (status, caching, body) = read(among(BUILT, path)).await;
            assert_eq!((status, &*caching), (StatusCode::OK, "no-cache"), "{path}");
            assert!(body.contains("llmlint"));
        }
        let (_, caching, body) = read(among(BUILT, "/assets/index-1a2b.js")).await;
        assert!(caching.contains("immutable"), "{caching}");
        assert_eq!(body, "draw()");
        let (status, ..) = read(among(BUILT, "/assets/index-0000.js")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn a_program_built_without_its_page_says_so_and_what_makes_one() {
        let (status, _, body) = read(among(&[], "/")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body.contains("ui-explorer:build"), "{body}");
    }
}
