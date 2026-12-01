//! Embedded single-page web frontend. Assets are compiled into the binary.

use actix_web::{web, HttpResponse};

const INDEX_HTML: &str = include_str!("static/index.html");
const APP_JS: &str = include_str!("static/app.js");
const APP_CSS: &str = include_str!("static/app.css");
const FAVICON: &str = include_str!("static/favicon.svg");

fn asset(content_type: &'static str, body: &'static str) -> HttpResponse {
    HttpResponse::Ok()
        .content_type(content_type)
        .insert_header(("Cache-Control", "no-cache"))
        .body(body)
}

pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.route(
        "/",
        web::get().to(|| async { asset("text/html; charset=utf-8", INDEX_HTML) }),
    )
    .route(
        "/static/app.js",
        web::get().to(|| async { asset("text/javascript; charset=utf-8", APP_JS) }),
    )
    .route(
        "/static/app.css",
        web::get().to(|| async { asset("text/css; charset=utf-8", APP_CSS) }),
    )
    .route(
        "/favicon.svg",
        web::get().to(|| async { asset("image/svg+xml", FAVICON) }),
    );
}
