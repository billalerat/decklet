//! The music being played, as Windows shows it above the volume: Apple Music, Spotify, browsers...

use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Storage::Streams::{Buffer, DataReader, InputStreamOptions},
    core::RuntimeType,
};
use windows_future::{AsyncStatus, IAsyncOperation};

use super::{MAX_COVER_BYTES, MediaCommand, Player};
use crate::windows_list;

/// A player that hangs must not block the others.
const PATIENCE: Duration = Duration::from_millis(1500);

fn wait(status: impl Fn() -> windows::core::Result<AsyncStatus>) -> Result<()> {
    let end = Instant::now() + PATIENCE;
    while status()? == AsyncStatus::Started {
        ensure!(Instant::now() < end, "Le lecteur ne répond pas.");
        std::thread::sleep(Duration::from_millis(2));
    }
    Ok(())
}

fn finish<T: RuntimeType + 'static>(operation: IAsyncOperation<T>) -> Result<T> {
    wait(|| operation.Status())?;
    Ok(operation.GetResults()?)
}

fn sessions() -> Result<Vec<Session>> {
    windows_list::use_com();
    let manager = finish(Manager::RequestAsync()?)?;
    let mut sessions: Vec<Session> = manager.GetSessions()?.into_iter().collect();
    // The one Windows would control with the keys of the keyboard comes first.
    if let Some(current) = manager.GetCurrentSession().ok().and_then(|session| session.SourceAppUserModelId().ok()) {
        sessions.sort_by_key(|session| session.SourceAppUserModelId().ok().as_ref() != Some(&current));
    }
    Ok(sessions)
}

fn find(app: &str) -> Result<Session> {
    let is_wanted = |session: &Session| session.SourceAppUserModelId().is_ok_and(|id| id.to_string_lossy() == app);
    sessions()?.into_iter().find(is_wanted).context("Ce lecteur est fermé.")
}

pub fn players() -> Result<Vec<Player>> {
    let read = |session: Session| -> Result<Player> {
        let properties = finish(session.TryGetMediaPropertiesAsync()?)?;
        Ok(Player {
            app: session.SourceAppUserModelId()?.to_string_lossy(),
            title: properties.Title()?.to_string_lossy(),
            artist: properties.Artist()?.to_string_lossy(),
            is_playing: session.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing,
            cover: None,
        })
    };
    // A player that is closing may refuse: the others still count.
    Ok(sessions()?.into_iter().filter_map(|session| read(session).ok()).collect())
}

pub fn cover(app: &str) -> Result<Option<Vec<u8>>> {
    let properties = finish(find(app)?.TryGetMediaPropertiesAsync()?)?;
    let Ok(reference) = properties.Thumbnail() else { return Ok(None) };
    let stream = finish(reference.OpenReadAsync()?)?;
    let size = stream.Size()?;
    if size == 0 || size > MAX_COVER_BYTES as u64 {
        return Ok(None);
    }
    let buffer = Buffer::Create(size as u32)?;
    let reading = stream.ReadAsync(&buffer, size as u32, InputStreamOptions::None)?;
    wait(|| reading.Status())?;
    let buffer = reading.GetResults()?;
    let mut data = vec![0; buffer.Length()? as usize];
    DataReader::FromBuffer(&buffer)?.ReadBytes(&mut data)?;
    Ok(Some(data))
}

pub fn command(app: &str, command: MediaCommand) -> Result<()> {
    let session = find(app)?;
    let is_accepted = finish(match command {
        MediaCommand::Toggle => session.TryTogglePlayPauseAsync()?,
        MediaCommand::Next => session.TrySkipNextAsync()?,
        MediaCommand::Previous => session.TrySkipPreviousAsync()?,
    })?;
    ensure!(is_accepted, "Le lecteur a refusé.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only reads: the user may be listening to something.
    #[test]
    fn describes_the_music_of_this_pc() {
        for player in players().unwrap() {
            assert!(!player.app.is_empty());
            let cover = cover(&player.app).unwrap();
            assert!(cover.is_none_or(|data| crate::store::ConfigFiles::image_type(&data).is_some()));
        }
        assert!(command("nothing", MediaCommand::Toggle).is_err());
    }
}
