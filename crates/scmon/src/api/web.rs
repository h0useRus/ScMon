//! The pages: the dashboard (`/`), the API explorer (`/docs`, Swagger UI in the RSI launcher's
//! colors), the OpenAPI document (`/openapi.json`) and their assets.

use axum::Router;
use axum::http::header;
use axum::response::{Html, IntoResponse, Redirect};
use axum::routing::get;
use utoipa_swagger_ui::SwaggerUi;

use super::Ctx;

const DASHBOARD: &str = include_str!("../../web/dashboard.html");
const DOCS: &str = include_str!("../../web/docs.html");
const THEME: &str = include_str!("../../web/theme.css");
const EMBLEM: &[u8] = include_bytes!("../../../../assets/icon/emblem.png");

pub fn routes() -> Router<Ctx> {
    Router::new()
        .route("/", get(|| async { Html(DASHBOARD) }))
        .route("/docs", get(|| async { Html(DOCS) }))
        .route("/docs/", get(|| async { Redirect::permanent("/docs") }))
        .route(
            "/assets/theme.css",
            get(|| async { ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], THEME) }),
        )
        .route(
            "/assets/emblem.png",
            get(|| async {
                (
                    [
                        (header::CONTENT_TYPE, "image/png"),
                        (header::CACHE_CONTROL, "max-age=86400"),
                    ],
                    EMBLEM,
                )
                    .into_response()
            }),
        )
        // Swagger UI's files (served from the binary) and /openapi.json.
        .merge(SwaggerUi::new("/swagger-ui").url("/openapi.json", super::openapi()))
}
