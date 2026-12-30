//! The dashboard's Add music page: a YouTube link into the music folder. Behind the same guard as
//! the rest of `/api/admin`.

use std::path::Path;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{RawQuery, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, post};
use octo_core::common::path_helper::PathHelper;
use serde::Deserialize;
use serde_json::{Value, json};

use super::add_music_names::{guess, video_id};
use super::plumbing::{error_json, ok, query_value};
use crate::app::AppState;
use crate::http::routes::RouteSet;

pub fn routes() -> RouteSet {
    RouteSet::new()
        .route("/api/admin/add-music/lookup", get(lookup))
        .route("/api/admin/add-music/link", post(add_link))
}

const NOT_A_LINK: &str = "That is not a YouTube video link.";

/// `GET lookup?url=`: the video's id and the names it suggests.
async fn lookup(State(state): State<AppState>, RawQuery(query): RawQuery) -> Response {
    let link = query_value(query.as_deref(), "url").unwrap_or_default();
    let Some(id) = video_id(&link) else {
        return error_json(StatusCode::BAD_REQUEST, NOT_A_LINK);
    };
    // oEmbed needs no key. The address is built from the checked id, never from the pasted text.
    let address = format!(
        "https://www.youtube.com/oembed?format=json&url=https%3A%2F%2Fwww.youtube.com%2Fwatch%3Fv%3D{id}"
    );
    let answer = async {
        let response = state
            .http
            .get(address)
            .timeout(Duration::from_secs(10))
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?;
        serde_json::from_str::<Value>(&response.text().await.ok()?).ok()
    }
    .await;
    // No answer still lets the names be typed by hand.
    let text = |key: &str| {
        answer
            .as_ref()
            .and_then(|a| a[key].as_str())
            .unwrap_or_default()
            .to_owned()
    };
    let (artist, title) = guess(&text("title"), &text("author_name"));
    ok(&json!({ "videoId": id, "artist": artist, "title": title }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AddLink {
    video_id: String,
    artist: String,
    title: String,
}

/// A name as one path part that cannot climb out of the folder or hide.
fn part(name: &str) -> String {
    let clean = PathHelper::sanitize_folder_name(name.trim().trim_start_matches('.'));
    clean.trim_start_matches('.').to_owned()
}

/// `POST link`: downloads the audio to `<music>/<artist>/<title>`; never replaces a file.
async fn add_link(State(state): State<AppState>, body: Bytes) -> Response {
    let Ok(asked) = serde_json::from_slice::<AddLink>(&body) else {
        return error_json(StatusCode::BAD_REQUEST, "Send videoId, artist and title.");
    };
    let link = format!("youtu.be/{}", asked.video_id);
    let (artist, title) = (asked.artist.trim(), asked.title.trim());
    if video_id(&link).is_none() {
        return error_json(StatusCode::BAD_REQUEST, NOT_A_LINK);
    }
    let (folder, file) = (part(artist), part(title));
    if artist.is_empty() || title.is_empty() || folder.is_empty() || file.is_empty() {
        return error_json(StatusCode::BAD_REQUEST, "Fill in the artist and the title.");
    }
    let root = state.navidrome_song_path_resolver.music_root();
    let dest = Path::new(&root).join(folder).join(file);
    let dest = dest.to_string_lossy();
    if ["opus", "m4a", "mp3"]
        .iter()
        .any(|ext| Path::new(&format!("{dest}.{ext}")).exists())
    {
        return error_json(StatusCode::CONFLICT, "That song is already in the folder.");
    }
    let format = state.settings.current().subsonic.you_tube_download_format;
    let saved = state
        .you_tube_resolver
        .download(
            &asked.video_id,
            &dest,
            format.shim_name(),
            Some(artist),
            Some(title),
            &mut |_| {},
        )
        .await;
    let Some(path) = saved else {
        return error_json(
            StatusCode::BAD_GATEWAY,
            "The download failed. Octo's log says why.",
        );
    };
    // Navidrome mode has no scan to ask for here; it finds the file by itself.
    let _ = state.own_library.scan(false);
    ok(&json!({ "path": path }))
}
