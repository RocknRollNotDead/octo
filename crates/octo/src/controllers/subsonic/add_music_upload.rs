//! Uploads from the web player into the music folder (`octoAddMusicUpload`): one audio file,
//! cover or zip as the raw body, `path` in the query. Never replaces a file. The route is one of
//! `image_in::UPLOAD_ENDPOINTS`, so the gates leave its body unread.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::request::Parts;
use axum::response::Response;
use axum::routing::post;
use http_body_util::BodyExt;
use octo_core::common::layout::is_audio_name;
use octo_core::common::path_helper::PathHelper;
use serde_json::json;
use tokio::io::AsyncWriteExt;
use tracing::warn;

use super::accounts::subsonic_err;
use super::action_helpers::SubsonicCall;
use super::add_music::allowed;
use super::add_music_names::{is_cover, parts, zip_name};
use super::manage::common::manage_ok;
use crate::app::AppState;
use crate::http::routes::RouteSet;
use crate::services::manage::image_in::UploadBody;
use crate::services::subsonic::IncomingRequest;

/// The most bytes one upload may send.
const UPLOAD_LIMIT: u64 = 4 << 30;
/// The most bytes one zip may unpack to.
const UNPACKED_LIMIT: u64 = 10 << 30;
/// The most entries one zip may hold.
const ENTRY_LIMIT: usize = 10_000;

pub fn routes() -> RouteSet {
    RouteSet::new().subsonic("octoAddMusicUpload", post(upload))
}

/// What became of the files of one upload.
#[derive(Default)]
struct Report {
    added: usize,
    /// Already in the library folder.
    skipped: Vec<String>,
    /// Zip entries that could not be read or saved.
    failed: Vec<String>,
    /// Neither audio nor a cover, or an unsafe path.
    ignored: usize,
}

/// The place under `root` for an uploaded path; `None` for what is not taken.
fn place(root: &Path, path: &str) -> Option<PathBuf> {
    let parts = parts(path)?;
    let (file, folders) = parts.split_last()?;
    if !is_audio_name(file) && !is_cover(file) {
        return None;
    }
    let mut dest = root.to_path_buf();
    for folder in folders {
        dest.push(PathHelper::safe_name(&PathHelper::clean_name(folder), None));
    }
    let (stem, ext) = file.split_at(file.rfind('.')?);
    let stem = PathHelper::safe_name(&PathHelper::clean_name(stem), Some(ext));
    dest.push(format!("{stem}{ext}"));
    Some(dest)
}

/// Moves a finished file to its place; `false` when something is already there.
fn keep(temp: &Path, dest: &Path) -> io::Result<bool> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    // A hard link never replaces a file. Some mounted folders have none, so then look first.
    match fs::hard_link(temp, dest) {
        Ok(()) => fs::remove_file(temp).map(|()| true),
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(_) if dest.symlink_metadata().is_ok() => Ok(false),
        Err(_) => fs::rename(temp, dest).map(|()| true),
    }
}

/// Unpacks the audio and covers of `zip`, each written in `temp` first.
fn unpack(zip: &Path, temp: &Path, root: &Path, report: &mut Report) -> Result<(), &'static str> {
    const BROKEN: &str = "Octo could not read that zip.";
    let file = fs::File::open(zip).map_err(|_| BROKEN)?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| BROKEN)?;
    if archive.len() > ENTRY_LIMIT {
        return Err("That zip holds too many files.");
    }
    let staged = temp.join("entry");
    let mut left = UNPACKED_LIMIT;
    for index in 0..archive.len() {
        let mut entry = match archive.by_index(index) {
            Ok(entry) => entry,
            Err(err) => {
                warn!("add music: zip entry {index} cannot be read: {err}");
                report.failed.push(format!("file {} in the zip", index + 1));
                continue;
            }
        };
        if entry.is_dir() {
            continue;
        }
        let name = zip_name(entry.name_raw());
        let Some(dest) = place(root, &name).filter(|_| !entry.is_symlink()) else {
            report.ignored += 1;
            continue;
        };
        // One byte over what is left, so a lying header cannot fill the disk.
        let written = fs::File::create(&staged)
            .and_then(|mut out| io::copy(&mut (&mut entry).take(left + 1), &mut out));
        let kept = written.and_then(|size| {
            if size > left {
                return Ok(None);
            }
            left -= size;
            keep(&staged, &dest).map(Some)
        });
        match kept {
            Ok(Some(true)) => report.added += 1,
            Ok(Some(false)) => report.skipped.push(name),
            Ok(None) => return Err("That zip unpacks to more than 10 GB."),
            Err(err) => {
                warn!("add music: {name} was not saved: {err}");
                report.failed.push(name);
            }
        }
    }
    Ok(())
}

/// Writes the body to `dest` piece by piece.
async fn receive(mut body: Body, dest: &Path) -> Result<(), &'static str> {
    const UNSAVED: &str = "Octo could not save the file. Is there room in the music folder?";
    let mut out = tokio::fs::File::create(dest).await.map_err(|_| UNSAVED)?;
    let mut size = 0u64;
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|_| "The upload was cut off.")?;
        let Ok(chunk) = frame.into_data() else { continue };
        size += chunk.len() as u64;
        if size > UPLOAD_LIMIT {
            return Err("That file is over 4 GB.");
        }
        out.write_all(&chunk).await.map_err(|_| UNSAVED)?;
    }
    out.flush().await.map_err(|_| UNSAVED)
}

async fn save(root: PathBuf, path: String, body: Body) -> Result<Report, &'static str> {
    const NO_FOLDER: &str = "Octo cannot write to the music folder.";
    // Hidden, so the scanner passes it by; in the music folder, so a finished file only moves.
    // It is removed when dropped, also when the browser gives up.
    let temp = tempfile::Builder::new()
        .prefix(".octo-upload-")
        .tempdir_in(&root)
        .map_err(|_| NO_FOLDER)?;
    let received = temp.path().join("upload");
    let mut report = Report::default();
    if path.to_ascii_lowercase().ends_with(".zip") {
        receive(body, &received).await?;
        return tokio::task::spawn_blocking(move || {
            unpack(&received, temp.path(), &root, &mut report).map(|()| report)
        })
        .await
        .map_err(|_| "Octo could not unpack that zip.")?;
    }
    let dest = place(&root, &path);
    // Read to the end even when not taken, so the browser gets the answer.
    receive(body, &received).await?;
    match dest {
        None => report.ignored += 1,
        Some(dest) => match keep(&received, &dest) {
            Ok(true) => report.added += 1,
            Ok(false) => report.skipped.push(path),
            Err(err) => {
                warn!("add music: {path} was not saved: {err}");
                return Err(NO_FOLDER);
            }
        },
    }
    Ok(report)
}

/// The call as its query names it, with the body left unread.
fn query_call(state: &AppState, parts: Parts) -> SubsonicCall {
    let incoming = Arc::new(IncomingRequest::from_parts(&parts, Bytes::new()));
    let parameters = incoming.parameters();
    let format = parameters.get("f").map_or("xml", String::as_str).to_string();
    let proxy = state.subsonic_proxy.with_request(Arc::clone(&incoming));
    SubsonicCall {
        parts,
        incoming,
        parameters,
        format,
        proxy,
    }
}

async fn upload(State(state): State<AppState>, req: Request) -> Response {
    let (head, body) = req.into_parts();
    // With Family on, the gate leaves the body unread in this extension.
    let body = head
        .extensions
        .get::<UploadBody>()
        .and_then(UploadBody::take)
        .unwrap_or(body);
    // Sign-in and `path` come from the query alone.
    let call = match allowed(&state, query_call(&state, head)).await {
        Ok(call) => call,
        Err(refused) => return refused,
    };
    let path = call.param("path").unwrap_or_default().to_owned();
    let root = PathBuf::from(state.navidrome_song_path_resolver.music_root());
    match save(root, path, body).await {
        Ok(report) => {
            if report.added > 0 {
                // The watcher would find the files too; asking makes them show sooner.
                let _ = state.own_library.scan(false);
            }
            manage_ok(
                &call,
                "addMusic",
                json!({
                    "added": report.added,
                    "skipped": report.skipped,
                    "failed": report.failed,
                    "ignored": report.ignored,
                }),
            )
        }
        Err(words) => subsonic_err(&call, 0, words),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::write::SimpleFileOptions;

    use super::*;

    #[tokio::test]
    async fn a_zip_keeps_its_folders_and_replaces_nothing() {
        let music = tempfile::tempdir().expect("a folder");
        let root = music.path().to_path_buf();
        fs::create_dir_all(root.join("Band")).expect("a folder");
        fs::write(root.join("Band/old.mp3"), "kept").expect("a song");
        let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
        for name in [
            "Band/old.mp3",
            "Band/new.mp3",
            "Band/cover.jpg",
            "../out.mp3",
            "a.exe",
        ] {
            zip.start_file(name, SimpleFileOptions::default())
                .expect("an entry");
            zip.write_all(b"data").expect("bytes");
        }
        let bytes = zip.finish().expect("a zip").into_inner();

        let report = save(root.clone(), "all.zip".to_owned(), Body::from(bytes))
            .await
            .expect("saved");

        assert_eq!((report.added, report.ignored), (2, 2));
        assert_eq!(report.skipped, ["Band/old.mp3"]);
        assert_eq!(fs::read(root.join("Band/old.mp3")).expect("read"), b"kept");
        assert!(root.join("Band/new.mp3").exists());
        // The temporary folder is gone.
        assert_eq!(fs::read_dir(&root).expect("list").count(), 1);
    }
}
