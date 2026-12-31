//! Add music from the web player: a YouTube link into the music folder (`octoAddMusicLookup`,
//! `octoAddMusicLink`; files go through `add_music_upload`). Open to every signed-in person while Octo runs its own music server.

use std::path::Path;
use std::time::Duration;

use axum::extract::{Request, State};
use axum::response::Response;
use axum::routing::get;
use octo_core::common::path_helper::PathHelper;
use octo_core::settings::ServerMode;
use serde_json::{Value, json};
use tracing::warn;

use super::accounts::{authenticate_octo_call, subsonic_err};
use super::action_helpers::SubsonicCall;
use super::add_music_names::{guess, video_id};
use super::manage::common::manage_ok;
use crate::app::AppState;
use crate::http::routes::RouteSet;

pub fn routes() -> RouteSet {
    RouteSet::new()
        .subsonic("octoAddMusicLookup", get(lookup).post(lookup))
        .subsonic("octoAddMusicLink", get(add_link).post(add_link))
}

const NOT_A_LINK: &str = "That is not a YouTube video link.";

pub(super) async fn signed_in(state: &AppState, req: Request) -> Result<SubsonicCall, Response> {
    let call = SubsonicCall::read(state, req).await?;
    allowed(state, call).await
}

pub(super) async fn allowed(state: &AppState, call: SubsonicCall) -> Result<SubsonicCall, Response> {
    if state.settings.startup_mode().mode() != ServerMode::Octo {
        return Err(subsonic_err(
            &call,
            0,
            "Adding music needs Octo to run its own music server.",
        ));
    }
    authenticate_octo_call(state, &call)
        .await
        .map_err(|refused| *refused)?;
    Ok(call)
}

/// Artist and title as the video itself names them; empty when YouTube could not be asked.
async fn names(state: &AppState, id: &str) -> (String, String) {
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
            .await?
            .error_for_status()?;
        Ok::<String, reqwest::Error>(response.text().await?)
    }
    .await;
    match answer {
        Ok(body) => {
            let root: Value = serde_json::from_str(&body).unwrap_or_default();
            let text = |key: &str| root[key].as_str().unwrap_or_default().to_owned();
            if !text("title").is_empty() {
                return guess(&text("title"), &text("author_name"));
            }
        }
        Err(err) => warn!("add music: oEmbed did not name {id}: {err}"),
    }
    // Some videos refuse oEmbed; the shim's own lookup still names most of them.
    match state.you_tube_resolver.meta(id, None, false).await {
        Some(hit) if hit.video_id == id => guess(
            hit.title.as_deref().unwrap_or_default(),
            hit.channel.as_deref().unwrap_or_default(),
        ),
        _ => {
            warn!("add music: nothing named {id}");
            Default::default()
        }
    }
}

async fn lookup(State(state): State<AppState>, req: Request) -> Response {
    let call = match signed_in(&state, req).await {
        Ok(call) => call,
        Err(refused) => return refused,
    };
    let Some(id) = video_id(call.param("url").unwrap_or_default()) else {
        return subsonic_err(&call, 0, NOT_A_LINK);
    };
    let (artist, title) = names(&state, id).await;
    manage_ok(
        &call,
        "addMusic",
        json!({ "videoId": id, "artist": artist, "title": title }),
    )
}

/// A name as one path part that cannot climb out of the folder or hide.
fn part(name: &str) -> String {
    let clean = PathHelper::sanitize_folder_name(name.trim().trim_start_matches('.'));
    clean.trim_start_matches('.').to_owned()
}

/// Downloads the audio to `<music>/<artist>/<title>`; over a song there only with `replace=1`.
async fn add_link(State(state): State<AppState>, req: Request) -> Response {
    let call = match signed_in(&state, req).await {
        Ok(call) => call,
        Err(refused) => return refused,
    };
    let Some(id) =
        video_id(&format!("youtu.be/{}", call.param("videoId").unwrap_or_default())).map(str::to_owned)
    else {
        return subsonic_err(&call, 0, NOT_A_LINK);
    };
    let (artist, title) = (
        call.param("artist").unwrap_or_default().trim(),
        call.param("title").unwrap_or_default().trim(),
    );
    let (folder, file) = (part(artist), part(title));
    if artist.is_empty() || title.is_empty() || folder.is_empty() || file.is_empty() {
        return subsonic_err(&call, 10, "Fill in the artist and the title.");
    }
    let root = state.navidrome_song_path_resolver.music_root();
    let artist_folder = Path::new(&root).join(folder);
    let dest = artist_folder.join(file);
    let dest = dest.to_string_lossy();
    let there = ["opus", "m4a", "mp3"]
        .iter()
        .any(|ext| Path::new(&format!("{dest}.{ext}")).exists());
    if there && call.param("replace") != Some("1") {
        return manage_ok(&call, "addMusic", json!({ "added": false, "exists": true }));
    }
    // yt-dlp will not write over a file, so the song comes under a hidden name and is moved over.
    let fresh = artist_folder.join(format!(".octo-new-{id}"));
    let fresh = fresh.to_string_lossy();
    let format = state.settings.current().subsonic.you_tube_download_format;
    let saved = state
        .you_tube_resolver
        .download(
            &id,
            &fresh,
            format.shim_name(),
            Some(artist),
            Some(title),
            &mut |_| {},
        )
        .await;
    let Some(saved) = saved else {
        return subsonic_err(&call, 0, "The download failed. Octo's log says why.");
    };
    let ext = Path::new(&saved)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default();
    if let Err(err) = std::fs::rename(format!("{fresh}.{ext}"), format!("{dest}.{ext}")) {
        warn!("add music: {dest}.{ext} was not saved: {err}");
        return subsonic_err(&call, 0, "Octo could not save the song. Its log says why.");
    }
    // The same song in another format would stay as a second copy.
    for other in ["opus", "m4a", "mp3"].iter().filter(|other| **other != ext) {
        let _ = std::fs::remove_file(format!("{dest}.{other}"));
    }
    // The watcher would find the file too; asking makes it show sooner.
    let _ = state.own_library.scan(false);
    manage_ok(&call, "addMusic", json!({ "added": true }))
}
