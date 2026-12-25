mod app;
mod auth;
mod config;
mod cover;
mod lyrics;
mod spotify;
mod ui;

use app::{App, WorkerCmd, WorkerMsg};
use crossterm::{
    event::{self, Event, KeyEventKind},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};
use spotify::SpotifyClient;
use std::io;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

fn main() {
    if let Err(e) = run() {
        eprintln!("Ошибка: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let cfg = config::load_or_prompt_config()?;
    let tokens = auth::ensure_authenticated(&cfg.client_id)?;

    let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCmd>();
    let (msg_tx, msg_rx) = mpsc::channel::<WorkerMsg>();

    // Background worker keeps UI responsive with zero async runtime overhead
    let worker_client_id = cfg.client_id.clone();
    thread::spawn(move || {
        let mut client = SpotifyClient::new(worker_client_id, tokens);
        while let Ok(cmd) = cmd_rx.recv() {
            match cmd {
                WorkerCmd::PollPlayback => match client.get_playback() {
                    Ok(pb) => {
                        let _ = msg_tx.send(WorkerMsg::Playback(pb));
                    }
                    Err(e) => {
                        let _ = msg_tx.send(WorkerMsg::Error(e));
                    }
                },
                WorkerCmd::TogglePlay(was_playing) => {
                    let res = if was_playing {
                        client.pause()
                    } else {
                        client.play()
                    };
                    handle_action_result(res, &mut client, &msg_tx);
                }
                WorkerCmd::NextTrack => {
                    let res = client.next_track();
                    handle_action_result(res, &mut client, &msg_tx);
                }
                WorkerCmd::PrevTrack => {
                    let res = client.prev_track();
                    handle_action_result(res, &mut client, &msg_tx);
                }
                WorkerCmd::Seek(pos) => {
                    let res = client.seek(pos);
                    handle_action_result(res, &mut client, &msg_tx);
                }
                WorkerCmd::SetVolume(vol) => {
                    if let Err(e) = client.set_volume(vol) {
                        let _ = msg_tx.send(WorkerMsg::Error(e));
                    }
                }
                WorkerCmd::SetShuffle(state) => {
                    let res = client.set_shuffle(state);
                    handle_action_result(res, &mut client, &msg_tx);
                }
                WorkerCmd::SetRepeat(state) => {
                    let res = client.set_repeat(&state);
                    handle_action_result(res, &mut client, &msg_tx);
                }
                WorkerCmd::LoadPlaylists => match client.get_playlists() {
                    Ok(list) => {
                        let _ = msg_tx.send(WorkerMsg::Playlists(list));
                    }
                    Err(e) => {
                        let _ = msg_tx.send(WorkerMsg::Error(e));
                    }
                },
                WorkerCmd::LoadPlaylistTracks(id) => match client.get_playlist_tracks(&id) {
                    Ok(tracks) => {
                        let _ = msg_tx.send(WorkerMsg::PlaylistTracks(tracks));
                    }
                    Err(e) => {
                        let _ = msg_tx.send(WorkerMsg::Error(e));
                    }
                },
                WorkerCmd::Search(q) => match client.search_tracks(&q) {
                    Ok(tracks) => {
                        let _ = msg_tx.send(WorkerMsg::SearchResults(tracks));
                    }
                    Err(e) => {
                        let _ = msg_tx.send(WorkerMsg::Error(e));
                    }
                },
                WorkerCmd::LoadQueue => match client.get_queue() {
                    Ok(q) => {
                        let _ = msg_tx.send(WorkerMsg::Queue(q));
                    }
                    Err(e) => {
                        let _ = msg_tx.send(WorkerMsg::Error(e));
                    }
                },
                WorkerCmd::LoadDevices => match client.get_devices() {
                    Ok(devs) => {
                        let _ = msg_tx.send(WorkerMsg::Devices(devs));
                    }
                    Err(e) => {
                        let _ = msg_tx.send(WorkerMsg::Error(e));
                    }
                },
                WorkerCmd::TransferDevice(dev_id) => {
                    let res = client.transfer_playback(&dev_id);
                    handle_action_result(res, &mut client, &msg_tx);
                }
                WorkerCmd::PlayTrackUri(uri) => {
                    let res = client.play_track_uri(&uri);
                    handle_action_result(res, &mut client, &msg_tx);
                }
                WorkerCmd::PlayContextTrack(ctx, uri) => {
                    let res = client.play_context_uri(&ctx, Some(&uri));
                    handle_action_result(res, &mut client, &msg_tx);
                }
                WorkerCmd::FetchCover(url) => {
                    let tx = msg_tx.clone();
                    thread::spawn(move || {
                        if let Some(art) = cover::fetch_cover(&url) {
                            let _ = tx.send(WorkerMsg::Cover(art));
                        }
                    });
                }
                WorkerCmd::FetchLyrics {
                    track_id,
                    artist,
                    track,
                    album,
                    duration_ms,
                } => {
                    let tx = msg_tx.clone();
                    thread::spawn(move || {
                        let data = lyrics::fetch_lyrics(&artist, &track, &album, duration_ms);
                        let _ = tx.send(WorkerMsg::Lyrics { track_id, data });
                    });
                }
                WorkerCmd::TranslateLyrics { track_id, lines } => {
                    let tx = msg_tx.clone();
                    thread::spawn(move || match lyrics::translate_lines_to_ru(&lines) {
                        Ok(translated) => {
                            let _ = tx.send(WorkerMsg::TranslatedLyrics {
                                track_id,
                                lines: translated,
                            });
                        }
                        Err(e) => {
                            let _ = tx.send(WorkerMsg::Error(e));
                        }
                    });
                }
            }
        }
    });

    // Restore terminal cleanly even on panic
    let orig_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
        orig_hook(info);
    }));

    enable_raw_mode().map_err(|e| e.to_string())?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen).map_err(|e| e.to_string())?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).map_err(|e| e.to_string())?;

    let mut app = App::new(cmd_tx.clone());
    let _ = cmd_tx.send(WorkerCmd::PollPlayback);

    let mut last_poll = Instant::now();
    let poll_interval = Duration::from_secs(2);

    while !app.should_quit {
        while let Ok(msg) = msg_rx.try_recv() {
            app.handle_worker_msg(msg);
        }

        terminal
            .draw(|f| ui::draw(f, &mut app))
            .map_err(|e| e.to_string())?;

        if event::poll(Duration::from_millis(100)).map_err(|e| e.to_string())? {
            if let Event::Key(key) = event::read().map_err(|e| e.to_string())? {
                if key.kind == KeyEventKind::Press {
                    app.handle_key(key);
                }
            }
        }

        if last_poll.elapsed() >= poll_interval {
            last_poll = Instant::now();
            let _ = cmd_tx.send(WorkerCmd::PollPlayback);
        }
    }

    disable_raw_mode().map_err(|e| e.to_string())?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen).map_err(|e| e.to_string())?;
    terminal.show_cursor().map_err(|e| e.to_string())?;
    Ok(())
}

fn handle_action_result(
    res: Result<(), String>,
    client: &mut SpotifyClient,
    msg_tx: &mpsc::Sender<WorkerMsg>,
) {
    match res {
        Ok(()) => {
            thread::sleep(Duration::from_millis(250));
            if let Ok(pb) = client.get_playback() {
                let _ = msg_tx.send(WorkerMsg::Playback(pb));
            }
        }
        Err(e) => {
            let _ = msg_tx.send(WorkerMsg::Error(e));
        }
    }
}
