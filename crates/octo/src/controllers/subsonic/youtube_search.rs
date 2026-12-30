//! `octoYouTubeSearch`: the videos YouTube answers a search with, for the web player to add one of
//! them to the library (see `add_music`).

use axum::extract::{Request, State};
use axum::response::Response;
use axum::routing::get;
use serde_json::{Value, json};

use super::accounts::subsonic_err;
use super::add_music::signed_in;
use super::manage::common::manage_ok;
use crate::app::AppState;
use crate::http::routes::RouteSet;
use crate::services::you_tube::you_tube_resolver::Lookup;

pub fn routes() -> RouteSet {
    RouteSet::new().subsonic("octoYouTubeSearch", get(search).post(search))
}

async fn search(State(state): State<AppState>, req: Request) -> Response {
    let call = match signed_in(&state, req).await {
        Ok(call) => call,
        Err(refused) => return refused,
    };
    let query = call.param("query").unwrap_or_default().trim();
    let hits = match state.you_tube_resolver.search_list(query, None, 10).await {
        Lookup::Found(hits) => hits,
        Lookup::None => Vec::new(),
        Lookup::Failed(_) => return subsonic_err(&call, 0, "YouTube search did not answer."),
    };
    let videos: Vec<Value> = hits
        .iter()
        .map(|hit| {
            json!({
                "videoId": hit.video_id,
                "title": hit.title,
                "channel": hit.channel,
                "duration": hit.duration,
            })
        })
        .collect();
    manage_ok(&call, "youtube", json!({ "videos": videos }))
}
