use crate::cover::CoverArt;
use crate::lyrics::LyricsData;
use crate::spotify::{DeviceInfo, PlaybackState, PlaylistSummary, TrackInfo};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::ListState;
use std::sync::mpsc::Sender;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    NowPlaying,
    Playlists,
    Search,
    Queue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaylistFocus {
    List,
    Tracks,
}

pub enum WorkerCmd {
    PollPlayback,
    TogglePlay(bool),
    NextTrack,
    PrevTrack,
    Seek(u64),
    SetVolume(u8),
    SetShuffle(bool),
    SetRepeat(String),
    LoadPlaylists,
    LoadPlaylistTracks(String),
    Search(String),
    LoadQueue,
    LoadDevices,
    TransferDevice(String),
    PlayTrackUri(String),
    PlayContextTrack(String, String),
    FetchCover(String),
    FetchLyrics {
        track_id: String,
        artist: String,
        track: String,
        album: String,
        duration_ms: u64,
    },
    TranslateLyrics {
        track_id: String,
        lines: Vec<String>,
    },
}

pub enum WorkerMsg {
    Playback(Option<PlaybackState>),
    Playlists(Vec<PlaylistSummary>),
    PlaylistTracks(Vec<TrackInfo>),
    SearchResults(Vec<TrackInfo>),
    Queue(Vec<TrackInfo>),
    Devices(Vec<DeviceInfo>),
    Cover(CoverArt),
    Lyrics {
        track_id: String,
        data: LyricsData,
    },
    TranslatedLyrics {
        track_id: String,
        lines: Vec<String>,
    },
    Error(String),
}

pub struct App {
    pub should_quit: bool,
    pub tab: Tab,
    pub show_lyrics: bool,
    pub translate_lyrics: bool,
    pub translation_loading: bool,
    pub translated_lines: Option<Vec<String>>,
    pub lyrics_manual_scroll: Option<usize>,

    pub playback: Option<PlaybackState>,
    pub last_sync: Instant,
    pub current_track_id: String,

    pub cover: Option<CoverArt>,
    pub lyrics: Option<LyricsData>,
    pub lyrics_loading: bool,

    pub playlists: Vec<PlaylistSummary>,
    pub playlist_state: ListState,
    pub playlist_tracks: Vec<TrackInfo>,
    pub playlist_track_state: ListState,
    pub playlist_focus: PlaylistFocus,
    pub active_playlist_uri: String,

    pub search_query: String,
    pub search_editing: bool,
    pub search_results: Vec<TrackInfo>,
    pub search_state: ListState,

    pub queue: Vec<TrackInfo>,
    pub queue_state: ListState,

    pub show_devices: bool,
    pub devices: Vec<DeviceInfo>,
    pub device_state: ListState,

    pub status_msg: String,
    pub cmd_tx: Sender<WorkerCmd>,
}

impl App {
    pub fn new(cmd_tx: Sender<WorkerCmd>) -> Self {
        Self {
            should_quit: false,
            tab: Tab::NowPlaying,
            show_lyrics: false,
            translate_lyrics: false,
            translation_loading: false,
            translated_lines: None,
            lyrics_manual_scroll: None,
            playback: None,
            last_sync: Instant::now(),
            current_track_id: String::new(),
            cover: None,
            lyrics: None,
            lyrics_loading: false,
            playlists: Vec::new(),
            playlist_state: ListState::default(),
            playlist_tracks: Vec::new(),
            playlist_track_state: ListState::default(),
            playlist_focus: PlaylistFocus::List,
            active_playlist_uri: String::new(),
            search_query: String::new(),
            search_editing: false,
            search_results: Vec::new(),
            search_state: ListState::default(),
            queue: Vec::new(),
            queue_state: ListState::default(),
            show_devices: false,
            devices: Vec::new(),
            device_state: ListState::default(),
            status_msg: "Подключение к Spotify...".to_string(),
            cmd_tx,
        }
    }

    /// Smoothly interpolates track progress between Spotify API polls (for crisp synced lyrics).
    pub fn current_progress_ms(&self) -> u64 {
        let Some(ref pb) = self.playback else {
            return 0;
        };
        let duration = pb.track.as_ref().map(|t| t.duration_ms).unwrap_or(0);
        if pb.is_playing {
            let elapsed = self.last_sync.elapsed().as_millis() as u64;
            (pb.progress_ms + elapsed).min(duration)
        } else {
            pb.progress_ms.min(duration)
        }
    }

    fn request_translation_if_needed(&mut self) {
        if !self.translate_lyrics || self.translated_lines.is_some() || self.translation_loading {
            return;
        }
        if let Some(ref data) = self.lyrics {
            let raw = data.raw_lines();
            if !raw.is_empty() {
                self.translation_loading = true;
                let _ = self.cmd_tx.send(WorkerCmd::TranslateLyrics {
                    track_id: self.current_track_id.clone(),
                    lines: raw,
                });
            }
        }
    }

    pub fn handle_worker_msg(&mut self, msg: WorkerMsg) {
        match msg {
            WorkerMsg::Playback(pb) => {
                self.last_sync = Instant::now();
                if let Some(ref state) = pb {
                    if let Some(ref track) = state.track {
                        if track.id != self.current_track_id {
                            self.current_track_id = track.id.clone();
                            self.lyrics_manual_scroll = None;
                            self.lyrics = None;
                            self.translated_lines = None;
                            self.translation_loading = false;
                            self.lyrics_loading = true;
                            let _ = self.cmd_tx.send(WorkerCmd::FetchLyrics {
                                track_id: track.id.clone(),
                                artist: track.primary_artist.clone(),
                                track: track.name.clone(),
                                album: track.album.clone(),
                                duration_ms: track.duration_ms,
                            });
                            if let Some(ref url) = track.cover_url {
                                let need_cover = self
                                    .cover
                                    .as_ref()
                                    .map(|c| c.url != *url)
                                    .unwrap_or(true);
                                if need_cover {
                                    let _ = self.cmd_tx.send(WorkerCmd::FetchCover(url.clone()));
                                }
                            }
                        }
                    }
                    self.status_msg = format!("Устройство: {}", state.device_name);
                } else {
                    self.status_msg =
                        "Ничего не воспроизводится. Откройте Spotify или нажмите 'd'.".to_string();
                }
                self.playback = pb;
            }
            WorkerMsg::Playlists(list) => {
                self.playlists = list;
                if !self.playlists.is_empty() && self.playlist_state.selected().is_none() {
                    self.playlist_state.select(Some(0));
                }
            }
            WorkerMsg::PlaylistTracks(tracks) => {
                self.playlist_tracks = tracks;
                self.playlist_track_state.select(if self.playlist_tracks.is_empty() {
                    None
                } else {
                    Some(0)
                });
            }
            WorkerMsg::SearchResults(tracks) => {
                self.search_results = tracks;
                self.search_state.select(if self.search_results.is_empty() {
                    None
                } else {
                    Some(0)
                });
                self.status_msg = format!("Найдено треков: {}", self.search_results.len());
            }
            WorkerMsg::Queue(tracks) => {
                self.queue = tracks;
                if !self.queue.is_empty() && self.queue_state.selected().is_none() {
                    self.queue_state.select(Some(0));
                }
            }
            WorkerMsg::Devices(devs) => {
                let active_idx = devs.iter().position(|d| d.is_active).unwrap_or(0);
                self.devices = devs;
                if !self.devices.is_empty() {
                    self.device_state.select(Some(active_idx));
                }
            }
            WorkerMsg::Cover(art) => {
                self.cover = Some(art);
            }
            WorkerMsg::Lyrics { track_id, data } => {
                if track_id == self.current_track_id {
                    self.lyrics = Some(data);
                    self.lyrics_loading = false;
                    self.request_translation_if_needed();
                }
            }
            WorkerMsg::TranslatedLyrics { track_id, lines } => {
                if track_id == self.current_track_id {
                    self.translated_lines = Some(lines);
                    self.translation_loading = false;
                }
            }
            WorkerMsg::Error(e) => {
                self.translation_loading = false;
                self.status_msg = format!("⚠ {e}");
            }
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return;
        }

        // Device modal takes priority
        if self.show_devices {
            match key.code {
                KeyCode::Esc | KeyCode::Char('d') | KeyCode::Char('q') => {
                    self.show_devices = false;
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    move_selection(&mut self.device_state, self.devices.len(), 1);
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    move_selection(&mut self.device_state, self.devices.len(), -1);
                }
                KeyCode::Enter => {
                    if let Some(idx) = self.device_state.selected() {
                        if let Some(dev) = self.devices.get(idx) {
                            let _ = self.cmd_tx.send(WorkerCmd::TransferDevice(dev.id.clone()));
                            self.status_msg = format!("Переключение на {}...", dev.name);
                        }
                    }
                    self.show_devices = false;
                }
                _ => {}
            }
            return;
        }

        // Search input editing mode
        if self.tab == Tab::Search && self.search_editing {
            match key.code {
                KeyCode::Esc => {
                    self.search_editing = false;
                }
                KeyCode::Enter => {
                    self.search_editing = false;
                    let q = self.search_query.trim().to_string();
                    if !q.is_empty() {
                        self.status_msg = format!("Поиск: {q}...");
                        let _ = self.cmd_tx.send(WorkerCmd::Search(q));
                    }
                }
                KeyCode::Backspace => {
                    self.search_query.pop();
                }
                KeyCode::Char(c) => {
                    self.search_query.push(c);
                }
                _ => {}
            }
            return;
        }

        // Global shortcuts
        match key.code {
            KeyCode::Char('q') => {
                self.should_quit = true;
                return;
            }
            KeyCode::Char('l') | KeyCode::Char('L') => {
                self.show_lyrics = !self.show_lyrics;
                self.lyrics_manual_scroll = None;
                self.tab = Tab::NowPlaying;
                return;
            }
            KeyCode::Char('t') | KeyCode::Char('T') => {
                self.translate_lyrics = !self.translate_lyrics;
                if self.translate_lyrics {
                    self.show_lyrics = true;
                    self.tab = Tab::NowPlaying;
                    self.request_translation_if_needed();
                }
                return;
            }
            KeyCode::Char(' ') => {
                let is_playing = self.playback.as_ref().map(|p| p.is_playing).unwrap_or(false);
                if let Some(ref mut pb) = self.playback {
                    pb.progress_ms = self.current_progress_ms();
                    pb.is_playing = !is_playing;
                    self.last_sync = Instant::now();
                }
                let _ = self.cmd_tx.send(WorkerCmd::TogglePlay(is_playing));
                return;
            }
            KeyCode::Char('n') => {
                let _ = self.cmd_tx.send(WorkerCmd::NextTrack);
                return;
            }
            KeyCode::Char('p') => {
                let _ = self.cmd_tx.send(WorkerCmd::PrevTrack);
                return;
            }
            KeyCode::Right if self.tab == Tab::NowPlaying => {
                let pos = self.current_progress_ms().saturating_add(5000);
                let _ = self.cmd_tx.send(WorkerCmd::Seek(pos));
                return;
            }
            KeyCode::Left if self.tab == Tab::NowPlaying => {
                let pos = self.current_progress_ms().saturating_sub(5000);
                let _ = self.cmd_tx.send(WorkerCmd::Seek(pos));
                return;
            }
            KeyCode::Char('+') | KeyCode::Char('=') => {
                let vol = self
                    .playback
                    .as_ref()
                    .map(|p| p.volume_percent)
                    .unwrap_or(50)
                    .saturating_add(5)
                    .min(100);
                if let Some(ref mut pb) = self.playback {
                    pb.volume_percent = vol;
                }
                let _ = self.cmd_tx.send(WorkerCmd::SetVolume(vol));
                return;
            }
            KeyCode::Char('-') => {
                let vol = self
                    .playback
                    .as_ref()
                    .map(|p| p.volume_percent)
                    .unwrap_or(50)
                    .saturating_sub(5);
                if let Some(ref mut pb) = self.playback {
                    pb.volume_percent = vol;
                }
                let _ = self.cmd_tx.send(WorkerCmd::SetVolume(vol));
                return;
            }
            KeyCode::Char('s') => {
                let next = !self
                    .playback
                    .as_ref()
                    .map(|p| p.shuffle_state)
                    .unwrap_or(false);
                let _ = self.cmd_tx.send(WorkerCmd::SetShuffle(next));
                return;
            }
            KeyCode::Char('r') => {
                let cur = self
                    .playback
                    .as_ref()
                    .map(|p| p.repeat_state.as_str())
                    .unwrap_or("off");
                let next = match cur {
                    "off" => "context",
                    "context" => "track",
                    _ => "off",
                };
                let _ = self.cmd_tx.send(WorkerCmd::SetRepeat(next.to_string()));
                return;
            }
            KeyCode::Char('d') => {
                self.show_devices = true;
                let _ = self.cmd_tx.send(WorkerCmd::LoadDevices);
                return;
            }
            KeyCode::Char('/') => {
                self.tab = Tab::Search;
                self.search_editing = true;
                return;
            }
            KeyCode::Tab => {
                self.tab = match self.tab {
                    Tab::NowPlaying => {
                        if self.playlists.is_empty() {
                            let _ = self.cmd_tx.send(WorkerCmd::LoadPlaylists);
                        }
                        Tab::Playlists
                    }
                    Tab::Playlists => Tab::Search,
                    Tab::Search => {
                        let _ = self.cmd_tx.send(WorkerCmd::LoadQueue);
                        Tab::Queue
                    }
                    Tab::Queue => Tab::NowPlaying,
                };
                return;
            }
            _ => {}
        }

        // Tab-specific navigation
        match self.tab {
            Tab::NowPlaying => {
                if self.show_lyrics {
                    match key.code {
                        KeyCode::Down | KeyCode::Char('j') => {
                            let cur = self.lyrics_manual_scroll.unwrap_or(0);
                            self.lyrics_manual_scroll = Some(cur.saturating_add(1));
                        }
                        KeyCode::Up | KeyCode::Char('k') => {
                            let cur = self.lyrics_manual_scroll.unwrap_or(0);
                            self.lyrics_manual_scroll = Some(cur.saturating_sub(1));
                        }
                        KeyCode::Char('0') => {
                            self.lyrics_manual_scroll = None;
                        }
                        _ => {}
                    }
                }
            }
            Tab::Playlists => match key.code {
                KeyCode::Left | KeyCode::Char('h') => {
                    self.playlist_focus = PlaylistFocus::List;
                }
                KeyCode::Right => {
                    self.playlist_focus = PlaylistFocus::Tracks;
                }
                KeyCode::Down | KeyCode::Char('j') => match self.playlist_focus {
                    PlaylistFocus::List => {
                        move_selection(&mut self.playlist_state, self.playlists.len(), 1);
                    }
                    PlaylistFocus::Tracks => {
                        move_selection(
                            &mut self.playlist_track_state,
                            self.playlist_tracks.len(),
                            1,
                        );
                    }
                },
                KeyCode::Up | KeyCode::Char('k') => match self.playlist_focus {
                    PlaylistFocus::List => {
                        move_selection(&mut self.playlist_state, self.playlists.len(), -1);
                    }
                    PlaylistFocus::Tracks => {
                        move_selection(
                            &mut self.playlist_track_state,
                            self.playlist_tracks.len(),
                            -1,
                        );
                    }
                },
                KeyCode::Enter => match self.playlist_focus {
                    PlaylistFocus::List => {
                        if let Some(idx) = self.playlist_state.selected() {
                            if let Some(pl) = self.playlists.get(idx) {
                                self.active_playlist_uri = pl.uri.clone();
                                self.playlist_focus = PlaylistFocus::Tracks;
                                self.status_msg = format!("Загрузка: {}...", pl.name);
                                let _ = self
                                    .cmd_tx
                                    .send(WorkerCmd::LoadPlaylistTracks(pl.id.clone()));
                            }
                        }
                    }
                    PlaylistFocus::Tracks => {
                        if let Some(idx) = self.playlist_track_state.selected() {
                            if let Some(track) = self.playlist_tracks.get(idx) {
                                if !self.active_playlist_uri.is_empty() {
                                    let _ = self.cmd_tx.send(WorkerCmd::PlayContextTrack(
                                        self.active_playlist_uri.clone(),
                                        track.uri.clone(),
                                    ));
                                } else {
                                    let _ = self
                                        .cmd_tx
                                        .send(WorkerCmd::PlayTrackUri(track.uri.clone()));
                                }
                                self.status_msg = format!("Включаю: {}", track.name);
                            }
                        }
                    }
                },
                _ => {}
            },
            Tab::Search => match key.code {
                KeyCode::Char('i') => {
                    self.search_editing = true;
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    move_selection(&mut self.search_state, self.search_results.len(), 1);
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    move_selection(&mut self.search_state, self.search_results.len(), -1);
                }
                KeyCode::Enter => {
                    if let Some(idx) = self.search_state.selected() {
                        if let Some(track) = self.search_results.get(idx) {
                            let _ = self
                                .cmd_tx
                                .send(WorkerCmd::PlayTrackUri(track.uri.clone()));
                            self.status_msg = format!("Включаю: {}", track.name);
                        }
                    }
                }
                _ => {}
            },
            Tab::Queue => match key.code {
                KeyCode::Down | KeyCode::Char('j') => {
                    move_selection(&mut self.queue_state, self.queue.len(), 1);
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    move_selection(&mut self.queue_state, self.queue.len(), -1);
                }
                KeyCode::Enter => {
                    if let Some(idx) = self.queue_state.selected() {
                        if let Some(track) = self.queue.get(idx) {
                            let _ = self
                                .cmd_tx
                                .send(WorkerCmd::PlayTrackUri(track.uri.clone()));
                            self.status_msg = format!("Включаю: {}", track.name);
                        }
                    }
                }
                _ => {}
            },
        }
    }
}

fn move_selection(state: &mut ListState, len: usize, delta: i32) {
    if len == 0 {
        state.select(None);
        return;
    }
    let current = state.selected().unwrap_or(0) as i32;
    let next = (current + delta).clamp(0, (len - 1) as i32) as usize;
    state.select(Some(next));
}
