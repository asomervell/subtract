//! Same-origin appearance control for the Wland browser session.

use axum::{
    Json, Router,
    extract::DefaultBodyLimit,
    http::{HeaderMap, StatusCode, header},
    routing::post,
};
use serde::Deserialize;
use tokio::net::TcpListener;
use wayland_browser::appearance::{self, ColorScheme};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preference {
    scheme: ColorScheme,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:8082").await?;
    let routes = Router::new()
        .route("/appearance", post(change_appearance))
        .layer(DefaultBodyLimit::max(96));
    axum::serve(listener, routes).await?;
    Ok(())
}

async fn change_appearance(headers: HeaderMap, Json(preference): Json<Preference>) -> StatusCode {
    if !same_origin(&headers) {
        return StatusCode::FORBIDDEN;
    }
    match tokio::task::spawn_blocking(move || appearance::apply(preference.scheme)).await {
        Ok(Ok(())) => StatusCode::NO_CONTENT,
        error => {
            eprintln!("Set Linux appearance: {error:?}");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    }
}

fn same_origin(headers: &HeaderMap) -> bool {
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok());
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .and_then(|origin| {
            origin
                .strip_prefix("http://")
                .or_else(|| origin.strip_prefix("https://"))
        });
    host.is_some() && host == origin
}
