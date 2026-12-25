use crate::auth::refresh_access_token;
use crate::config::{save_tokens, TokenStore};
use serde::Deserialize;
use std::time::{SystemTime, UNIX_EPOCH};

const API_BASE: &str = "https://api.spotify.com/v1";

#[derive(Debug, Clone)]
pub struct TrackInfo {
    pub id: String,
    pub uri: String,
    pub name: String,
    pub artists: String,
    pub primary_artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub cover_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PlaybackState {
    pub is_playing: bool,
    pub progress_ms: u64,
    pub shuffle_state: bool,
    pub repeat_state: String,
    pub volume_percent: u8,
    pub device_name: String,
    pub track: Option<TrackInfo>,
}

#[derive(Debug, Clone)]
pub struct PlaylistSummary {
    pub id: String,
    pub uri: String,
    pub name: String,
    pub total_tracks: u32,
}

#[derive(Debug, Clone)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub device_type: String,
    pub is_active: bool,
    pub volume_percent: u8,
}

pub struct SpotifyClient {
    client_id: String,
    tokens: TokenStore,
}

impl SpotifyClient {
    pub fn new(client_id: String, tokens: TokenStore) -> Self {
        Self { client_id, tokens }
    }

    fn ensure_fresh_token(&mut self) -> Result<String, String> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        if self.tokens.expires_at <= now + 30 {
            if let Some(ref refresh) = self.tokens.refresh_token.clone() {
                let fresh = refresh_access_token(&self.client_id, refresh)?;
                let _ = save_tokens(&fresh);
                self.tokens = fresh;
            }
        }
        Ok(self.tokens.access_token.clone())
    }

    fn force_refresh(&mut self) -> Result<(), String> {
        if let Some(ref refresh) = self.tokens.refresh_token.clone() {
            let fresh = refresh_access_token(&self.client_id, refresh)?;
            let _ = save_tokens(&fresh);
            self.tokens = fresh;
            Ok(())
        } else {
            Err("Сессия истекла, перезапустите spottui".to_string())
        }
    }

    fn get_json<T: for<'de> Deserialize<'de>>(&mut self, endpoint: &str) -> Result<Option<T>, String> {
        let url = format!("{API_BASE}{endpoint}");
        for attempt in 0..2 {
            let token = self.ensure_fresh_token()?;
            match ureq::get(&url)
                .set("Authorization", &format!("Bearer {token}"))
                .call()
            {
                Ok(resp) => {
                    if resp.status() == 204 {
                        return Ok(None);
                    }
                    let parsed = resp
                        .into_json::<T>()
                        .map_err(|e| format!("Ошибка JSON ({endpoint}): {e}"))?;
                    return Ok(Some(parsed));
                }
                Err(ureq::Error::Status(401, _)) if attempt == 0 => {
                    self.force_refresh()?;
                }
                Err(ureq::Error::Status(code, resp)) => {
                    let msg = resp.into_string().unwrap_or_default();
                    return Err(format!("Spotify HTTP {code}: {msg}"));
                }
                Err(e) => return Err(format!("Сетевая ошибка: {e}")),
            }
        }
        Err("Не удалось выполнить запрос после обновления токена".to_string())
    }

    fn send_empty(&mut self, method: &str, endpoint: &str) -> Result<(), String> {
        let url = format!("{API_BASE}{endpoint}");
        for attempt in 0..2 {
            let token = self.ensure_fresh_token()?;
            let req = match method {
                "POST" => ureq::post(&url),
                "PUT" => ureq::put(&url),
                _ => ureq::post(&url),
            };
            match req
                .set("Authorization", &format!("Bearer {token}"))
                .set("Content-Length", "0")
                .call()
            {
                Ok(_) => return Ok(()),
                Err(ureq::Error::Status(401, _)) if attempt == 0 => {
                    self.force_refresh()?;
                }
                Err(ureq::Error::Status(404, _)) => {
                    return Err("Нет активного устройства Spotify. Нажмите 'd' чтобы выбрать устройство.".to_string());
                }
                Err(ureq::Error::Status(403, _)) => {
                    return Err("Для управления воспроизведением нужен Spotify Premium.".to_string());
                }
                Err(ureq::Error::Status(code, _)) => {
                    return Err(format!("Spotify HTTP {code}"));
                }
                Err(e) => return Err(format!("Ошибка сети: {e}")),
            }
        }
        Ok(())
    }

    fn put_json(&mut self, endpoint: &str, body: serde_json::Value) -> Result<(), String> {
        let url = format!("{API_BASE}{endpoint}");
        for attempt in 0..2 {
            let token = self.ensure_fresh_token()?;
            match ureq::put(&url)
                .set("Authorization", &format!("Bearer {token}"))
                .send_json(body.clone())
            {
                Ok(_) => return Ok(()),
                Err(ureq::Error::Status(401, _)) if attempt == 0 => {
                    self.force_refresh()?;
                }
                Err(ureq::Error::Status(404, _)) => {
                    return Err("Нет активного устройства Spotify (нажмите 'd').".to_string());
                }
                Err(ureq::Error::Status(code, _)) => {
                    return Err(format!("Spotify HTTP {code}"));
                }
                Err(e) => return Err(format!("Ошибка сети: {e}")),
            }
        }
        Ok(())
    }

    pub fn get_playback(&mut self) -> Result<Option<PlaybackState>, String> {
        let raw: Option<RawPlayback> = self.get_json("/me/player")?;
        Ok(raw.map(|p| PlaybackState {
            is_playing: p.is_playing,
            progress_ms: p.progress_ms.unwrap_or(0),
            shuffle_state: p.shuffle_state,
            repeat_state: p.repeat_state,
            volume_percent: p.device.volume_percent.unwrap_or(50) as u8,
            device_name: p.device.name,
            track: p.item.map(convert_track),
        }))
    }

    pub fn play(&mut self) -> Result<(), String> {
        self.send_empty("PUT", "/me/player/play")
    }

    pub fn pause(&mut self) -> Result<(), String> {
        self.send_empty("PUT", "/me/player/pause")
    }

    pub fn next_track(&mut self) -> Result<(), String> {
        self.send_empty("POST", "/me/player/next")
    }

    pub fn prev_track(&mut self) -> Result<(), String> {
        self.send_empty("POST", "/me/player/previous")
    }

    pub fn seek(&mut self, position_ms: u64) -> Result<(), String> {
        self.send_empty("PUT", &format!("/me/player/seek?position_ms={position_ms}"))
    }

    pub fn set_volume(&mut self, volume: u8) -> Result<(), String> {
        let clamped = volume.min(100);
        self.send_empty("PUT", &format!("/me/player/volume?volume_percent={clamped}"))
    }

    pub fn set_shuffle(&mut self, state: bool) -> Result<(), String> {
        self.send_empty("PUT", &format!("/me/player/shuffle?state={state}"))
    }

    pub fn set_repeat(&mut self, state: &str) -> Result<(), String> {
        self.send_empty("PUT", &format!("/me/player/repeat?state={state}"))
    }

    pub fn play_track_uri(&mut self, uri: &str) -> Result<(), String> {
        self.put_json("/me/player/play", serde_json::json!({ "uris": [uri] }))
    }

    pub fn play_context_uri(&mut self, context_uri: &str, offset_uri: Option<&str>) -> Result<(), String> {
        let body = if let Some(track_uri) = offset_uri {
            serde_json::json!({
                "context_uri": context_uri,
                "offset": { "uri": track_uri }
            })
        } else {
            serde_json::json!({ "context_uri": context_uri })
        };
        self.put_json("/me/player/play", body)
    }

    pub fn get_playlists(&mut self) -> Result<Vec<PlaylistSummary>, String> {
        let raw: Option<RawPlaylistsPage> = self.get_json("/me/playlists?limit=50")?;
        let mut out = vec![PlaylistSummary {
            id: "__liked__".to_string(),
            uri: String::new(),
            name: "♥ Любимые треки".to_string(),
            total_tracks: 0,
        }];
        if let Some(page) = raw {
            for item in page.items {
                out.push(PlaylistSummary {
                    id: item.id,
                    uri: item.uri,
                    name: item.name,
                    total_tracks: item.tracks.total,
                });
            }
        }
        Ok(out)
    }

    pub fn get_playlist_tracks(&mut self, playlist_id: &str) -> Result<Vec<TrackInfo>, String> {
        if playlist_id == "__liked__" {
            let raw: Option<RawSavedTracksPage> = self.get_json("/me/tracks?limit=50")?;
            return Ok(raw
                .map(|p| p.items.into_iter().map(|i| convert_track(i.track)).collect())
                .unwrap_or_default());
        }
        let raw: Option<RawPlaylistTracksPage> =
            self.get_json(&format!("/playlists/{playlist_id}/tracks?limit=50"))?;
        Ok(raw
            .map(|p| {
                p.items
                    .into_iter()
                    .filter_map(|i| i.track.map(convert_track))
                    .collect()
            })
            .unwrap_or_default())
    }

    pub fn search_tracks(&mut self, query: &str) -> Result<Vec<TrackInfo>, String> {
        let endpoint = format!(
            "/search?q={}&type=track&limit=25",
            urlencoding::encode(query)
        );
        let raw: Option<RawSearchResponse> = self.get_json(&endpoint)?;
        Ok(raw
            .and_then(|r| r.tracks)
            .map(|t| t.items.into_iter().map(convert_track).collect())
            .unwrap_or_default())
    }

    pub fn get_queue(&mut self) -> Result<Vec<TrackInfo>, String> {
        let raw: Option<RawQueueResponse> = self.get_json("/me/player/queue")?;
        Ok(raw
            .map(|q| q.queue.into_iter().map(convert_track).collect())
            .unwrap_or_default())
    }

    pub fn get_devices(&mut self) -> Result<Vec<DeviceInfo>, String> {
        let raw: Option<RawDevicesResponse> = self.get_json("/me/player/devices")?;
        Ok(raw
            .map(|d| {
                d.devices
                    .into_iter()
                    .filter_map(|dev| {
                        Some(DeviceInfo {
                            id: dev.id?,
                            name: dev.name,
                            device_type: dev.device_type,
                            is_active: dev.is_active,
                            volume_percent: dev.volume_percent.unwrap_or(50) as u8,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    pub fn transfer_playback(&mut self, device_id: &str) -> Result<(), String> {
        self.put_json(
            "/me/player",
            serde_json::json!({
                "device_ids": [device_id],
                "play": true
            }),
        )
    }
}

fn convert_track(raw: RawTrack) -> TrackInfo {
    let primary_artist = raw
        .artists
        .first()
        .map(|a| a.name.clone())
        .unwrap_or_else(|| "Unknown".to_string());
    let artists = raw
        .artists
        .iter()
        .map(|a| a.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");

    // Pick medium (~300px) image to save bandwidth and RAM
    let cover_url = raw
        .album
        .images
        .iter()
        .min_by_key(|img| img.width.unwrap_or(640).abs_diff(300))
        .map(|img| img.url.clone());

    TrackInfo {
        id: raw.id.unwrap_or_default(),
        uri: raw.uri,
        name: raw.name,
        artists,
        primary_artist,
        album: raw.album.name,
        duration_ms: raw.duration_ms,
        cover_url,
    }
}

#[derive(Deserialize)]
struct RawPlayback {
    is_playing: bool,
    progress_ms: Option<u64>,
    shuffle_state: bool,
    repeat_state: String,
    device: RawDevice,
    item: Option<RawTrack>,
}

#[derive(Deserialize)]
struct RawDevice {
    id: Option<String>,
    name: String,
    #[serde(rename = "type")]
    device_type: String,
    is_active: bool,
    volume_percent: Option<u32>,
}

#[derive(Deserialize)]
struct RawTrack {
    id: Option<String>,
    uri: String,
    name: String,
    duration_ms: u64,
    artists: Vec<RawArtist>,
    album: RawAlbum,
}

#[derive(Deserialize)]
struct RawArtist {
    name: String,
}

#[derive(Deserialize)]
struct RawAlbum {
    name: String,
    images: Vec<RawImage>,
}

#[derive(Deserialize)]
struct RawImage {
    url: String,
    width: Option<u32>,
}

#[derive(Deserialize)]
struct RawPlaylistsPage {
    items: Vec<RawPlaylist>,
}

#[derive(Deserialize)]
struct RawPlaylist {
    id: String,
    uri: String,
    name: String,
    tracks: RawTracksRef,
}

#[derive(Deserialize)]
struct RawTracksRef {
    total: u32,
}

#[derive(Deserialize)]
struct RawSavedTracksPage {
    items: Vec<RawSavedTrackItem>,
}

#[derive(Deserialize)]
struct RawSavedTrackItem {
    track: RawTrack,
}

#[derive(Deserialize)]
struct RawPlaylistTracksPage {
    items: Vec<RawPlaylistTrackItem>,
}

#[derive(Deserialize)]
struct RawPlaylistTrackItem {
    track: Option<RawTrack>,
}

#[derive(Deserialize)]
struct RawSearchResponse {
    tracks: Option<RawTracksList>,
}

#[derive(Deserialize)]
struct RawTracksList {
    items: Vec<RawTrack>,
}

#[derive(Deserialize)]
struct RawQueueResponse {
    queue: Vec<RawTrack>,
}

#[derive(Deserialize)]
struct RawDevicesResponse {
    devices: Vec<RawDevice>,
}
