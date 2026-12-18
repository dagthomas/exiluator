//! The local HTTP server the web UI talks to (`main/src/server.ts`, `proxy.ts`,
//! `host-files/ConfigStore.ts` and `host-files/file-uploads.ts`).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{HeaderMap, HeaderName, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use futures_util::{SinkExt, StreamExt};
use md5::{Digest, Md5};
use rust_embed::RustEmbed;
use serde_json::{Value, json};

use crate::bus::Bus;
use crate::core::Msg;

/// The built web UI (`renderer/dist`), embedded in release builds.
#[derive(RustEmbed)]
#[folder = "../../renderer/dist"]
#[exclude = "*.map"]
struct Renderer;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const UPLOAD_LIMIT: usize = 16_000_000;

/// Hosts the proxy forwards to; anything else is refused.
const PROXY_HOSTS: &[&str] = &[
    "www.pathofexile.com",
    "ru.pathofexile.com",
    "pathofexile.tw",
    "poe.kakaogames.com",
    "jp.pathofexile.com",
    "de.pathofexile.com",
    "es.pathofexile.com",
    "br.pathofexile.com",
    "fr.pathofexile.com",
    "th.pathofexile.com",
    "poe.ninja",
    "www.poeprices.info",
    "api.exiledexchange2.dev",
    // Item and currency icons, for the native craft window.
    "web.poecdn.com",
];

#[derive(Clone)]
pub struct AppState {
    pub bus: Arc<Bus>,
    pub core: Sender<Msg>,
    pub data_dir: PathBuf,
    pub http: reqwest::Client,
}

pub fn config_path(data_dir: &Path) -> PathBuf {
    data_dir.join("config.json")
}

pub fn http_client() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .cookie_store(true)
        .user_agent(format!(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) \
             poepricecheck/{VERSION} Chrome/144.0.0.0 Safari/537.36"
        ))
        .build()
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/config", get(get_config))
        .route("/events", get(events))
        .route(
            "/uploads/{*name}",
            get(get_upload)
                .post(post_upload)
                .layer(DefaultBodyLimit::max(UPLOAD_LIMIT)),
        )
        .route("/proxy/{*rest}", any(proxy))
        .fallback(static_file)
        .with_state(state)
}

async fn get_config(State(state): State<AppState>) -> Response {
    let contents = tokio::fs::read_to_string(config_path(&state.data_dir))
        .await
        .ok();
    let body = json!({
        "version": VERSION,
        // Updating is not part of this build: the state stays at its initial value.
        "updater": { "state": "initial" },
        "contents": contents,
    });
    json_response(&body)
}

fn json_response(body: &Value) -> Response {
    (
        [(header::CONTENT_TYPE, "application/json")],
        body.to_string(),
    )
        .into_response()
}

async fn static_file(uri: Uri) -> Response {
    let path = match uri.path() {
        "/" => "index.html",
        other => other.trim_start_matches('/'),
    };
    match Renderer::get(path) {
        Some(file) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            (
                [(header::CONTENT_TYPE, mime.as_ref().to_owned())],
                file.data.into_owned(),
            )
                .into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn events(State(state): State<AppState>, uri: Uri, upgrade: WebSocketUpgrade) -> Response {
    // `?native=1`: the native price window rather than a web client.
    let native = uri
        .query()
        .is_some_and(|query| query.split('&').any(|pair| pair == "native=1"));
    upgrade.on_upgrade(move |socket| client_session(state, socket, native))
}

async fn client_session(state: AppState, socket: WebSocket, native: bool) {
    let (mut sink, mut stream) = socket.split();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let id = if native {
        state.bus.connect_native(tx)
    } else {
        state.bus.connect(tx)
    };
    if native {
        state
            .bus
            .log("info [price-ui] The native price window joined.");
    }

    let writer = tokio::spawn(async move {
        while let Some(text) = rx.recv().await {
            if sink.send(Message::Text(text.into())).await.is_err() {
                break;
            }
        }
    });

    while let Some(Ok(message)) = stream.next().await {
        let text = match message {
            Message::Text(text) => text.to_string(),
            Message::Binary(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Message::Close(_) => break,
            Message::Ping(_) | Message::Pong(_) => continue,
        };
        let Ok(event) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        let Some(name) = event.get("name").and_then(Value::as_str) else {
            continue;
        };
        if name == "CLIENT->MAIN::used-recently" {
            state.bus.mark_active(id);
        }
        let payload = event.get("payload").cloned().unwrap_or(Value::Null);
        // The core thread ends only when the app is quitting.
        let _ = state.core.send(Msg::Client {
            name: name.to_owned(),
            payload,
        });
    }

    if native {
        state.bus.disconnect_native(id);
        state
            .bus
            .log("info [price-ui] The native price window left.");
    } else if state.bus.disconnect(id) {
        let _ = state.core.send(Msg::Client {
            name: "CLIENT->MAIN::used-recently".to_owned(),
            payload: json!({ "isOverlay": true }),
        });
    }
    writer.abort();
}

fn uploads_dir(state: &AppState) -> PathBuf {
    state.data_dir.join("files")
}

/// The last path component only, so a request cannot reach outside the uploads folder.
fn upload_file_name(uri: &Uri) -> Option<String> {
    let name = uri.path().strip_prefix("/uploads/")?;
    let name = Path::new(name).file_name()?.to_str()?;
    Some(name.to_owned())
}

async fn get_upload(State(state): State<AppState>, uri: Uri) -> Response {
    let Some(name) = upload_file_name(&uri) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match tokio::fs::read(uploads_dir(&state).join(&name)).await {
        Ok(bytes) => {
            let mime = mime_guess::from_path(&name).first_or_octet_stream();
            ([(header::CONTENT_TYPE, mime.as_ref().to_owned())], bytes).into_response()
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn post_upload(State(state): State<AppState>, uri: Uri, body: Bytes) -> Response {
    let extension = upload_file_name(&uri)
        .and_then(|name| {
            Path::new(&name)
                .extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| format!(".{ext}"))
        })
        .unwrap_or_default();
    let name = format!("{}{extension}", hex::encode(Md5::digest(&body)));

    let dir = uploads_dir(&state);
    let written = async {
        tokio::fs::create_dir_all(&dir).await?;
        tokio::fs::write(dir.join(&name), &body).await
    }
    .await;
    match written {
        Ok(()) => json_response(&json!({ "name": name })),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// Request headers the proxy does not forward.
fn is_dropped_request_header(name: &HeaderName) -> bool {
    let name = name.as_str();
    name.starts_with("sec-")
        || matches!(
            name,
            "host" | "origin" | "content-length" | "connection" | "user-agent" | "accept-encoding"
        )
}

/// Response headers that describe the upstream connection or encoding, not the body we send.
fn is_dropped_response_header(name: &HeaderName) -> bool {
    matches!(
        name.as_str(),
        "content-encoding" | "content-length" | "transfer-encoding" | "connection"
    )
}

async fn proxy(State(state): State<AppState>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let target = parts
        .uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .and_then(|pq| pq.strip_prefix("/proxy/"))
        .unwrap_or_default();
    let host = target.split(['/', '?']).next().unwrap_or_default();
    if !PROXY_HOSTS.contains(&host) {
        return StatusCode::FORBIDDEN.into_response();
    }

    let mut headers = HeaderMap::new();
    for (name, value) in &parts.headers {
        if !is_dropped_request_header(name) {
            headers.append(name.clone(), value.clone());
        }
    }

    let mut upstream = state
        .http
        .request(parts.method.clone(), format!("https://{target}"))
        .headers(headers);
    if parts.method != Method::GET && parts.method != Method::HEAD {
        let Ok(bytes) = axum::body::to_bytes(body, UPLOAD_LIMIT).await else {
            return StatusCode::PAYLOAD_TOO_LARGE.into_response();
        };
        upstream = upstream.body(bytes);
    }

    match upstream.send().await {
        Ok(response) => {
            let mut builder = Response::builder().status(response.status());
            for (name, value) in response.headers() {
                if !is_dropped_response_header(name) {
                    builder = builder.header(name, value);
                }
            }
            builder
                .body(Body::from_stream(response.bytes_stream()))
                .unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response())
        }
        Err(error) => {
            state.bus.log(&format!("error [proxy] {error} ({host})"));
            StatusCode::BAD_GATEWAY.into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upload_names_cannot_leave_the_folder() {
        let uri: Uri = "/uploads/..%2F..%2Fsecret.txt".parse().unwrap();
        // Percent-encoded separators are not decoded, so this is one odd file name.
        assert_eq!(
            upload_file_name(&uri).as_deref(),
            Some("..%2F..%2Fsecret.txt")
        );
        let uri: Uri = "/uploads/a/../../b.png".parse().unwrap();
        assert_eq!(upload_file_name(&uri).as_deref(), Some("b.png"));
        let uri: Uri = "/uploads/..".parse().unwrap();
        assert_eq!(upload_file_name(&uri), None);
    }

    #[test]
    fn drops_browser_only_request_headers() {
        assert!(is_dropped_request_header(&HeaderName::from_static(
            "sec-fetch-mode"
        )));
        assert!(is_dropped_request_header(&header::ORIGIN));
        assert!(!is_dropped_request_header(&header::CONTENT_TYPE));
    }
}
