//! Uploads from the web player into the music folder (`octoAddMusicUpload`): one audio file,
//! cover, zip or rar as the raw body, `path` in the query. A song already there (the same album
//! and name, or else the same place) is skipped, and replaced where it lies with `replace=1`. The route is
//! one of `image_in::UPLOAD_ENDPOINTS`, so the gates leave its body unread.

use std::collections::HashSet;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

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
use super::add_music_index::{Song, files, song_of, songs};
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
/// The most entries one archive may hold.
const ENTRY_LIMIT: usize = 10_000;

pub fn routes() -> RouteSet {
    RouteSet::new().subsonic("octoAddMusicUpload", post(upload))
}

/// What became of the files of one upload.
#[derive(Default)]
struct Report {
    added: usize,
    replaced: usize,
    /// Already in the library folder.
    skipped: Vec<String>,
    /// Archive entries that could not be read or saved.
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

/// Moves a finished file to its place, over the one already there.
fn keep(temp: &Path, dest: &Path) -> io::Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(temp, dest)
}

/// `name (2)` and so on: the first that is free.
fn free(dest: &Path) -> PathBuf {
    let stem = dest.file_stem().unwrap_or_default().to_string_lossy();
    let ext = dest.extension().unwrap_or_default().to_string_lossy();
    (2..)
        .map(|n| dest.with_file_name(format!("{stem} ({n}).{ext}")))
        .find(|path| path.symlink_metadata().is_err())
        .unwrap_or_else(|| dest.to_path_buf())
}

/// The files of one upload on their way into the music folder.
struct Intake {
    root: PathBuf,
    replace: bool,
    /// The songs there before this upload.
    songs: Vec<(Song, PathBuf)>,
    /// What this upload has put down, so that one of its files never stands for another.
    written: HashSet<PathBuf>,
    report: Report,
}

impl Intake {
    fn new(root: PathBuf, replace: bool) -> Self {
        let songs = songs(&root);
        Self {
            root,
            replace,
            songs,
            written: HashSet::new(),
            report: Report::default(),
        }
    }

    /// Puts the staged file, sent as `name`, where it belongs.
    fn take(&mut self, staged: &Path, name: &str) {
        let Some(dest) = place(&self.root, name) else {
            self.report.ignored += 1;
            return;
        };
        if let Err(err) = self.put(staged, name, dest) {
            warn!("add music: {name} was not saved: {err}");
            self.report.failed.push(name.to_owned());
        }
    }

    fn put(&mut self, staged: &Path, name: &str, mut dest: PathBuf) -> io::Result<()> {
        // A cover is never asked about: the one there stays unless replacing.
        if is_cover(name) {
            if !self.replace && dest.exists() {
                return Ok(());
            }
            keep(staged, &dest)?;
            self.report.added += 1;
            return Ok(());
        }
        let inside = dest.strip_prefix(&self.root).unwrap_or(&dest);
        let song = song_of(inside, staged);
        let fresh = |path: &Path| !self.written.contains(path) && path.exists();
        let same: Vec<&PathBuf> = self
            .songs
            .iter()
            .filter(|(there, path)| there.same(&song) && fresh(path))
            .map(|(_, path)| path)
            .collect();
        // Of several copies: the one in the same place, else one of the same kind.
        let mut old = same
            .iter()
            .find(|path| ***path == dest)
            .or_else(|| same.iter().find(|path| path.extension() == dest.extension()))
            .or_else(|| same.first())
            .map(|path| (*path).clone());
        if old.is_none() && dest.symlink_metadata().is_ok() {
            // The same place: the same song, unless the tags of both say otherwise.
            if song_of(inside, &dest).differs(&song) {
                dest = free(&dest);
            } else {
                old = Some(dest.clone());
            }
        }
        let Some(old) = old else {
            keep(staged, &dest)?;
            self.written.insert(dest);
            self.report.added += 1;
            return Ok(());
        };
        if !self.replace {
            self.report.skipped.push(name.to_owned());
            return Ok(());
        }
        // Where the old one lies, under its name, with the new file's kind.
        let target = old.with_extension(dest.extension().unwrap_or_default());
        if target != old && target.symlink_metadata().is_ok() {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists));
        }
        keep(staged, &target)?;
        if target != old {
            fs::remove_file(&old)?;
        }
        self.written.insert(target);
        self.report.replaced += 1;
        Ok(())
    }
}

/// Unpacks the audio and covers of `zip`, each written in `temp` first.
fn unpack_zip(zip: &Path, temp: &Path, intake: &mut Intake) -> Result<(), &'static str> {
    const BROKEN: &str = "Octo could not read that zip.";
    let file = fs::File::open(zip).map_err(|_| BROKEN)?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| BROKEN)?;
    if archive.len() > ENTRY_LIMIT {
        return Err("That zip holds too many files.");
    }
    let mut left = UNPACKED_LIMIT;
    for index in 0..archive.len() {
        let mut entry = match archive.by_index(index) {
            Ok(entry) => entry,
            Err(err) => {
                warn!("add music: zip entry {index} cannot be read: {err}");
                let words = format!("file {} in the zip", index + 1);
                intake.report.failed.push(words);
                continue;
            }
        };
        if entry.is_dir() {
            continue;
        }
        let name = zip_name(entry.name_raw());
        if entry.is_symlink() || place(&intake.root, &name).is_none() {
            intake.report.ignored += 1;
            continue;
        }
        // With its extension, which the tag reader goes by.
        let ext = name.rsplit('.').next().unwrap_or_default();
        let staged = temp.join(format!("entry.{ext}"));
        // One byte over what is left, so a lying header cannot fill the disk.
        let written = fs::File::create(&staged)
            .and_then(|mut out| io::copy(&mut (&mut entry).take(left + 1), &mut out));
        match written {
            Ok(size) if size > left => return Err("That zip unpacks to more than 10 GB."),
            Ok(size) => {
                left -= size;
                intake.take(&staged, &name);
            }
            Err(err) => {
                warn!("add music: {name} was not unpacked: {err}");
                intake.report.failed.push(name);
            }
        }
    }
    Ok(())
}

/// Unpacks `rar` with `unrar` into `temp`, then takes its audio and covers. `unrar` removes what
/// it could not unpack whole, so the rest of a damaged archive is still taken.
fn unpack_rar(rar: &Path, temp: &Path, intake: &mut Intake) -> Result<(), &'static str> {
    const BROKEN: &str = "Octo could not read that rar. A password or a split archive?";
    let out = temp.join("rar");
    fs::create_dir(&out).map_err(|_| BROKEN)?;
    let log = temp.join("unrar.log");
    let said = fs::File::create(&log).map_err(|_| BROKEN)?;
    let complaints = said.try_clone().map_err(|_| BROKEN)?;
    // The folder to unpack into ends in a slash, or unrar takes it for a file to unpack.
    let mut into = out.clone().into_os_string();
    into.push("/");
    let mut unrar = Command::new("unrar")
        // Extract, overwrite, ask for no password, errors only.
        .args(["x", "-o+", "-p-", "-y", "-idq"])
        .arg(rar)
        .arg(into)
        // Without a locale the names that are not ASCII come out wrong.
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null())
        .stdout(said)
        .stderr(complaints)
        .spawn()
        .map_err(|_| "This Octo cannot open rar files: unrar is not installed.")?;
    // unrar has no limits of its own, so its folder is watched while it writes.
    let (status, unpacked) = loop {
        let status = unrar.try_wait().map_err(|_| BROKEN)?;
        let unpacked = files(&out, true);
        let size: u64 = unpacked.iter().map(|(_, meta)| meta.len()).sum();
        if size > UNPACKED_LIMIT || unpacked.len() > ENTRY_LIMIT {
            let _ = unrar.kill();
            let _ = unrar.wait();
            return Err("That rar holds too much: the limit is 10 GB and 10,000 files.");
        }
        if let Some(status) = status {
            break (status, unpacked);
        }
        std::thread::sleep(Duration::from_millis(300));
    };
    if !status.success() {
        let said = fs::read(&log).unwrap_or_default();
        let said = String::from_utf8_lossy(&said);
        let lines = said.lines().filter(|line| !line.trim().is_empty());
        let problems: Vec<&str> = lines.take(20).collect();
        warn!("add music: unrar {status}: {}", problems.join(" | "));
        // Stopped from outside, it may have left a file cut short.
        if status.code().is_none() || unpacked.is_empty() {
            return Err(BROKEN);
        }
        let words = "part of the rar could not be read (Octo's log names the files)";
        intake.report.failed.push(words.to_owned());
    }
    for (path, _) in unpacked {
        let Ok(name) = path.strip_prefix(&out) else {
            continue;
        };
        intake.take(&path, &name.to_string_lossy());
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

async fn save(root: PathBuf, path: String, replace: bool, body: Body) -> Result<Report, &'static str> {
    const NO_FOLDER: &str = "Octo cannot write to the music folder.";
    const STOPPED: &str = "Octo could not finish with that file.";
    // Hidden, so the scanner passes it by; in the music folder, so a finished file only moves.
    // It is removed when dropped, also when the browser gives up.
    let temp = tempfile::Builder::new()
        .prefix(".octo-upload-")
        .tempdir_in(&root)
        .map_err(|_| NO_FOLDER)?;
    let ext = path.rsplit('.').next().unwrap_or_default();
    let ext = ext.to_ascii_lowercase();
    let safe = !ext.is_empty() && ext.chars().all(|c| c.is_ascii_alphanumeric());
    let received = temp
        .path()
        .join(format!("upload.{}", if safe { &ext } else { "bin" }));
    // Read to the end even when not taken, so the browser gets the answer.
    receive(body, &received).await?;
    tokio::task::spawn_blocking(move || {
        let mut intake = Intake::new(root, replace);
        match ext.as_str() {
            "zip" => unpack_zip(&received, temp.path(), &mut intake)?,
            "rar" => unpack_rar(&received, temp.path(), &mut intake)?,
            _ => intake.take(&received, &path),
        }
        Ok(intake.report)
    })
    .await
    .map_err(|_| STOPPED)?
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
    let replace = call.param("replace") == Some("1");
    match save(root, path, replace, body).await {
        Ok(report) => {
            if report.added + report.replaced > 0 {
                // The watcher would find the files too; asking makes them show sooner.
                let _ = state.own_library.scan(false);
            }
            manage_ok(
                &call,
                "addMusic",
                json!({
                    "added": report.added,
                    "replaced": report.replaced,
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

    use lofty::config::WriteOptions;
    use lofty::tag::{Accessor, Tag, TagExt, TagType};
    use zip::write::SimpleFileOptions;

    use super::*;

    /// A short WAV with these tags, made in `dir`.
    fn song(dir: &Path, title: &str, samples: u8) -> Vec<u8> {
        let data = vec![0u8; usize::from(samples) * 2];
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + data.len() as u32).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x44\xac\0\0\x88\x58\x01\0\x02\0\x10\0data");
        wav.extend((data.len() as u32).to_le_bytes());
        wav.extend(data);
        let path = dir.join("made.wav");
        fs::write(&path, wav).expect("a wav");
        let mut tag = Tag::new(TagType::Id3v2);
        tag.set_artist("Band".to_owned());
        tag.set_album("Record".to_owned());
        tag.set_title(title.to_owned());
        tag.save_to_path(&path, WriteOptions::default()).expect("tags");
        fs::read(path).expect("bytes")
    }

    async fn send(root: &Path, path: &str, replace: bool, bytes: Vec<u8>) -> Report {
        save(root.to_path_buf(), path.to_owned(), replace, Body::from(bytes))
            .await
            .expect("saved")
    }

    #[tokio::test]
    async fn untagged_copies_match_by_folder_and_name() {
        let music = tempfile::tempdir().expect("a folder");
        let root = music.path();
        let data = || b"data".to_vec();
        let old = "Дискография/(2016) Русская мечта. Часть 2/Порнофильмы - Велосипед.mp3";
        assert_eq!(send(root, old, false, data()).await.added, 1);
        for again in [
            "ПФ/Дискография/(2016) Русская мечта. Часть 2/Порнофильмы - Велосипед.mp3",
            "Русская мечта, Часть 2/01 - Велосипед.mp3",
            "X/Русская мечта. Часть 2 (2016)/mp3/Порнофильмы_-_Велосипед.mp3",
        ] {
            assert_eq!(send(root, again, false, data()).await.skipped, [again]);
        }
        // Another album, and another song with the same ending.
        let other = "Другой альбом/Порнофильмы - Велосипед.mp3";
        assert_eq!(send(root, other, false, data()).await.added, 1);
        let remix = "(2016) Русская мечта. Часть 2/Кто-то - Велосипед (Remix).mp3";
        assert_eq!(send(root, remix, false, data()).await.added, 1);
    }

    #[tokio::test]
    async fn the_same_tags_elsewhere_are_the_same_song() {
        let music = tempfile::tempdir().expect("a folder");
        let made = tempfile::tempdir().expect("a folder");
        let root = music.path();
        let first = song(made.path(), "One", 10);
        let second = song(made.path(), "One", 20);
        assert_eq!(send(root, "Old/a.wav", false, first).await.added, 1);

        let report = send(root, "New/b.wav", false, second.clone()).await;
        assert_eq!(report.skipped, ["New/b.wav"]);
        assert!(!root.join("New").exists());

        let report = send(root, "New/b.wav", true, second.clone()).await;
        assert_eq!((report.added, report.replaced), (0, 1));
        assert_eq!(fs::read(root.join("Old/a.wav")).expect("read"), second);
        assert!(!root.join("New").exists());

        // Another song under a taken name keeps both.
        let other = song(made.path(), "Two", 10);
        assert_eq!(send(root, "Old/a.wav", false, other).await.added, 1);
        assert!(root.join("Old/a (2).wav").exists());
    }

    #[tokio::test]
    async fn a_zip_keeps_its_folders_and_asks_before_replacing() {
        let music = tempfile::tempdir().expect("a folder");
        let root = music.path();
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

        let report = send(root, "all.zip", false, bytes.clone()).await;
        assert_eq!((report.added, report.ignored), (2, 2));
        assert_eq!(report.skipped, ["Band/old.mp3"]);
        assert_eq!(fs::read(root.join("Band/old.mp3")).expect("read"), b"kept");

        let report = send(root, "all.zip", true, bytes).await;
        assert!(report.failed.is_empty());
        assert_eq!(fs::read(root.join("Band/old.mp3")).expect("read"), b"data");
        // The temporary folder is gone.
        assert_eq!(fs::read_dir(root).expect("list").count(), 1);
    }
}
