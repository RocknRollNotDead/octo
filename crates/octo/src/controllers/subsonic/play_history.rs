//! getPlayHistory (Octo's own): the caller's latest plays from every app, outside songs
//! among them, out of the listening log.

use std::collections::HashMap;

use axum::extract::{Request, State};
use axum::response::IntoResponse;
use axum::routing::get;
use serde_json::{Value, json};

use super::caller_checks::{SubsonicCall, refuse_unless_signed_in, signed_in_user};
use crate::app::AppState;
use crate::http::error::AppResult;
use crate::http::routes::RouteSet;

const DEFAULT_COUNT: usize = 100;
const MAX_COUNT: usize = 200;

pub fn routes() -> RouteSet {
    RouteSet::new().subsonic("getPlayHistory", get(get_play_history).post(get_play_history))
}

async fn get_play_history(State(state): State<AppState>, req: Request) -> AppResult {
    let call = match SubsonicCall::read(&state, req).await {
        Ok(call) => call,
        Err(response) => return Ok(response),
    };
    if let Some(refused) = refuse_unless_signed_in(&state, &call, "json").await? {
        return Ok(refused);
    }
    let username = signed_in_user(&state, &call).await?;
    // With from and to (RFC 3339): every play of that period, as the log has it.
    let time = |name: &str| {
        call.param_opt(name)
            .and_then(|t| chrono::DateTime::parse_from_rfc3339(&t).ok())
    };
    if let (Some(from), Some(to)) = (time("from"), time("to")) {
        let log = state.listening.clone();
        let plays = tokio::task::spawn_blocking(move || log.plays_of(&username))
            .await
            .unwrap_or_default();
        let songs = plays
            .into_iter()
            .filter(|p| p.played_at >= from && p.played_at < to)
            .map(|p| {
                json!({
                    "id": p.song_id,
                    "title": p.title,
                    "artist": p.artist,
                    "album": p.album,
                    "coverArt": p.cover_id,
                    "genre": p.genre,
                    "seconds": p.seconds,
                    "played": p.played_at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                })
            })
            .collect();
        return Ok(answer(songs));
    }
    let count = call
        .param_opt("count")
        .and_then(|c| c.parse::<usize>().ok())
        .unwrap_or(DEFAULT_COUNT)
        .min(MAX_COUNT);
    let log = state.listening.clone();
    let plays = tokio::task::spawn_blocking(move || log.latest_of(&username, count))
        .await
        .unwrap_or_default();

    // The log keeps no lengths, so each song is looked up once for its own.
    let resolver = super::stars::resolver(&state, &call);
    let mut lengths: HashMap<String, Option<i64>> = HashMap::new();
    let mut songs: Vec<Value> = Vec::with_capacity(plays.len());
    for play in plays {
        if !lengths.contains_key(&play.song_id) {
            let length = resolver
                .resolve_scrobble_with_details(&play.song_id, &call.parameters)
                .await
                .and_then(|(song, _)| song.duration)
                .map(i64::from);
            lengths.insert(play.song_id.clone(), length);
        }
        songs.push(json!({
            "id": play.song_id,
            "title": play.title,
            "artist": play.artist,
            "album": play.album,
            "coverArt": play.cover_id,
            "duration": lengths[&play.song_id].unwrap_or(0),
            "played": play.played_at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            "isExternal": !play.is_local,
        }));
    }
    Ok(answer(songs))
}

fn answer(songs: Vec<Value>) -> axum::response::Response {
    let body = json!({ "subsonic-response": {
        "status": "ok",
        "version": "1.16.1",
        "playHistory": { "song": songs },
    }});
    (
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        body.to_string(),
    )
        .into_response()
}
