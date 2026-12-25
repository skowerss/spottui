use crate::app::{App, PlaylistFocus, Tab};
use crate::cover::CoverWidget;
use crate::lyrics::{active_line_index, LyricsData};
use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Gauge, List, ListItem, Paragraph, Tabs, Wrap},
    Frame,
};

const SPOTIFY_GREEN: Color = Color::Rgb(29, 185, 84);
const TRANSLATION_CYAN: Color = Color::Rgb(120, 210, 235);
const SURFACE_DARK: Color = Color::Rgb(18, 18, 18);
const TEXT_MUTED: Color = Color::Rgb(160, 160, 160);
const TEXT_DIM: Color = Color::Rgb(105, 105, 105);

pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    frame.render_widget(Block::default().style(Style::default().bg(SURFACE_DARK)), area);

    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // Header tabs
            Constraint::Min(10),   // Main content
            Constraint::Length(4), // Progress bar + transport
            Constraint::Length(1), // Status / keybindings
        ])
        .split(area);

    draw_header(frame, app, root[0]);

    match app.tab {
        Tab::NowPlaying => draw_now_playing(frame, app, root[1]),
        Tab::Playlists => draw_playlists(frame, app, root[1]),
        Tab::Search => draw_search(frame, app, root[1]),
        Tab::Queue => draw_queue(frame, app, root[1]),
    }

    draw_player_bar(frame, app, root[2]);
    draw_footer(frame, app, root[3]);

    if app.show_devices {
        draw_devices_modal(frame, app, area);
    }
}

fn draw_header(frame: &mut Frame, app: &App, area: Rect) {
    let titles = vec![" ♪ Плеер ", " ≡ Плейлисты ", " ⌕ Поиск ", " ☰ Очередь "];
    let selected = match app.tab {
        Tab::NowPlaying => 0,
        Tab::Playlists => 1,
        Tab::Search => 2,
        Tab::Queue => 3,
    };

    let badges = Line::from(vec![
        Span::styled(
            if app.show_lyrics {
                " [L: Субтитры ВКЛ]"
            } else {
                " [L: Субтитры]"
            },
            Style::default().fg(if app.show_lyrics {
                SPOTIFY_GREEN
            } else {
                TEXT_MUTED
            }),
        ),
        Span::styled(
            if app.translate_lyrics {
                " [T: RU ВКЛ] "
            } else {
                " [T: RU] "
            },
            Style::default().fg(if app.translate_lyrics {
                TRANSLATION_CYAN
            } else {
                TEXT_MUTED
            }),
        ),
    ])
    .right_aligned();

    let tabs = Tabs::new(titles)
        .select(selected)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(Color::DarkGray))
                .title(Span::styled(
                    " spottui ",
                    Style::default()
                        .fg(SPOTIFY_GREEN)
                        .add_modifier(Modifier::BOLD),
                ))
                .title_bottom(badges),
        )
        .highlight_style(
            Style::default()
                .fg(Color::Black)
                .bg(SPOTIFY_GREEN)
                .add_modifier(Modifier::BOLD),
        )
        .style(Style::default().fg(Color::White));

    frame.render_widget(tabs, area);
}

fn draw_now_playing(frame: &mut Frame, app: &App, area: Rect) {
    if app.show_lyrics {
        if area.width >= 76 {
            let chunks = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(44), Constraint::Percentage(56)])
                .split(area);
            draw_cover_and_meta(frame, app, chunks[0]);
            draw_lyrics_panel(frame, app, chunks[1]);
        } else {
            draw_lyrics_panel(frame, app, area);
        }
    } else {
        draw_cover_and_meta(frame, app, area);
    }
}

fn draw_cover_and_meta(frame: &mut Frame, app: &App, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::DarkGray))
        .title(" Сейчас играет ");
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(8),    // Cover art
            Constraint::Length(5), // Track info
        ])
        .split(inner);

    if let Some(ref cover) = app.cover {
        frame.render_widget(CoverWidget { cover }, sections[0]);
    } else {
        let placeholder = Paragraph::new("\n♪\nНет обложки")
            .alignment(Alignment::Center)
            .style(Style::default().fg(TEXT_DIM));
        frame.render_widget(placeholder, sections[0]);
    }

    let meta_lines = if let Some(track) = app.playback.as_ref().and_then(|p| p.track.as_ref()) {
        vec![
            Line::from(""),
            Line::from(Span::styled(
                track.name.clone(),
                Style::default()
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(Span::styled(
                track.artists.clone(),
                Style::default().fg(SPOTIFY_GREEN),
            )),
            Line::from(Span::styled(
                track.album.clone(),
                Style::default().fg(TEXT_MUTED),
            )),
        ]
    } else {
        vec![
            Line::from(""),
            Line::from(Span::styled(
                "Ничего не играет",
                Style::default().fg(TEXT_MUTED),
            )),
            Line::from(Span::styled(
                "Нажмите Tab чтобы выбрать плейлист или / для поиска",
                Style::default().fg(TEXT_DIM),
            )),
        ]
    };

    let meta = Paragraph::new(meta_lines)
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true });
    frame.render_widget(meta, sections[1]);
}

fn draw_lyrics_panel(frame: &mut Frame, app: &App, area: Rect) {
    let title = if app.translation_loading {
        " Субтитры (перевод на RU...) "
    } else if app.lyrics_manual_scroll.is_some() {
        " Субтитры (ручная прокрутка, 0 — авто) "
    } else if app.translate_lyrics {
        " Субтитры + Перевод RU (T — выкл) "
    } else {
        " Субтитры (T — перевод RU) "
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(SPOTIFY_GREEN))
        .title(Span::styled(
            title,
            Style::default()
                .fg(SPOTIFY_GREEN)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if app.lyrics_loading {
        let p = Paragraph::new("\nЗагрузка субтитров из LRCLIB...")
            .alignment(Alignment::Center)
            .style(Style::default().fg(TEXT_MUTED));
        frame.render_widget(p, inner);
        return;
    }

    let visible_height = inner.height as usize;
    if visible_height == 0 {
        return;
    }

    let show_ru = app.translate_lyrics && app.translated_lines.is_some();

    match app.lyrics {
        Some(LyricsData::Synced(ref lines)) => {
            let progress = app.current_progress_ms();
            let active = active_line_index(lines, progress);
            let center_idx = app
                .lyrics_manual_scroll
                .or(active)
                .unwrap_or(0)
                .min(lines.len().saturating_sub(1));

            let lines_per_entry = if show_ru { 2 } else { 1 };
            let visible_entries = (visible_height / lines_per_entry).max(1);
            let half = visible_entries / 2;
            let start = center_idx.saturating_sub(half);
            let end = (start + visible_entries).min(lines.len());

            let mut rendered: Vec<Line> = Vec::with_capacity((end - start) * lines_per_entry);
            for i in start..end {
                let text = lines[i].text.as_str();
                let is_active = Some(i) == active;
                let is_past = active.map(|a| i < a).unwrap_or(false);

                if is_active {
                    rendered.push(Line::from(Span::styled(
                        format!("▸ {text}"),
                        Style::default()
                            .fg(SPOTIFY_GREEN)
                            .add_modifier(Modifier::BOLD),
                    )));
                } else if is_past {
                    rendered.push(Line::from(Span::styled(text, Style::default().fg(TEXT_DIM))));
                } else {
                    rendered.push(Line::from(Span::styled(text, Style::default().fg(Color::White))));
                }

                if show_ru {
                    if let Some(ru) = app.translated_lines.as_ref().and_then(|v| v.get(i)) {
                        if !ru.is_empty() && ru != text {
                            let ru_style = if is_active {
                                Style::default().fg(TRANSLATION_CYAN)
                            } else if is_past {
                                Style::default().fg(TEXT_DIM)
                            } else {
                                Style::default().fg(TEXT_MUTED)
                            };
                            rendered.push(Line::from(Span::styled(ru.as_str(), ru_style)));
                        }
                    }
                }
            }

            let p = Paragraph::new(rendered)
                .alignment(Alignment::Center)
                .wrap(Wrap { trim: true });
            frame.render_widget(p, inner);
        }
        Some(LyricsData::Plain(ref lines)) => {
            let scroll = app.lyrics_manual_scroll.unwrap_or(0) as u16;
            let mut rendered: Vec<Line> = Vec::new();
            for (i, l) in lines.iter().enumerate() {
                rendered.push(Line::from(Span::styled(
                    l.as_str(),
                    Style::default().fg(Color::White),
                )));
                if show_ru {
                    if let Some(ru) = app.translated_lines.as_ref().and_then(|v| v.get(i)) {
                        if !ru.is_empty() && ru != l {
                            rendered.push(Line::from(Span::styled(
                                ru.as_str(),
                                Style::default().fg(TRANSLATION_CYAN),
                            )));
                        }
                    }
                }
            }
            let p = Paragraph::new(rendered)
                .alignment(Alignment::Center)
                .scroll((scroll, 0))
                .wrap(Wrap { trim: true });
            frame.render_widget(p, inner);
        }
        Some(LyricsData::NotFound) | None => {
            let p = Paragraph::new("\nСубтитры для этого трека не найдены.")
                .alignment(Alignment::Center)
                .style(Style::default().fg(TEXT_MUTED));
            frame.render_widget(p, inner);
        }
    }
}

fn draw_playlists(frame: &mut Frame, app: &mut App, area: Rect) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(35), Constraint::Percentage(65)])
        .split(area);

    let left_border = if app.playlist_focus == PlaylistFocus::List {
        SPOTIFY_GREEN
    } else {
        Color::DarkGray
    };
    let right_border = if app.playlist_focus == PlaylistFocus::Tracks {
        SPOTIFY_GREEN
    } else {
        Color::DarkGray
    };

    let pl_items: Vec<ListItem> = app
        .playlists
        .iter()
        .map(|p| {
            let label = if p.total_tracks > 0 {
                format!("{} ({})", p.name, p.total_tracks)
            } else {
                p.name.clone()
            };
            ListItem::new(label)
        })
        .collect();

    let pl_list = List::new(pl_items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(left_border))
                .title(" Плейлисты (Enter — открыть) "),
        )
        .highlight_style(
            Style::default()
                .fg(Color::Black)
                .bg(SPOTIFY_GREEN)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");
    frame.render_stateful_widget(pl_list, cols[0], &mut app.playlist_state);

    let tr_items: Vec<ListItem> = app
        .playlist_tracks
        .iter()
        .map(|t| {
            ListItem::new(format!(
                "{} — {}  [{}]",
                t.name,
                t.artists,
                format_ms(t.duration_ms)
            ))
        })
        .collect();

    let tr_list = List::new(tr_items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(right_border))
                .title(" Треки (Enter — играть, ← — назад) "),
        )
        .highlight_style(
            Style::default()
                .fg(Color::Black)
                .bg(SPOTIFY_GREEN)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");
    frame.render_stateful_widget(tr_list, cols[1], &mut app.playlist_track_state);
}

fn draw_search(frame: &mut Frame, app: &mut App, area: Rect) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(5)])
        .split(area);

    let input_border = if app.search_editing {
        SPOTIFY_GREEN
    } else {
        Color::DarkGray
    };
    let input_text = if app.search_editing {
        format!("{}▌", app.search_query)
    } else if app.search_query.is_empty() {
        "Нажмите '/' или 'i' для ввода запроса...".to_string()
    } else {
        app.search_query.clone()
    };

    let input = Paragraph::new(input_text)
        .style(Style::default().fg(if app.search_editing {
            Color::White
        } else {
            TEXT_MUTED
        }))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(input_border))
                .title(" Поиск треков (Enter — искать, Esc — к списку) "),
        );
    frame.render_widget(input, rows[0]);

    let items: Vec<ListItem> = app
        .search_results
        .iter()
        .map(|t| {
            ListItem::new(format!(
                "{} — {} ({}) [{}]",
                t.name,
                t.artists,
                t.album,
                format_ms(t.duration_ms)
            ))
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(Color::DarkGray))
                .title(" Результаты (Enter — воспроизвести) "),
        )
        .highlight_style(
            Style::default()
                .fg(Color::Black)
                .bg(SPOTIFY_GREEN)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");
    frame.render_stateful_widget(list, rows[1], &mut app.search_state);
}

fn draw_queue(frame: &mut Frame, app: &mut App, area: Rect) {
    let items: Vec<ListItem> = app
        .queue
        .iter()
        .enumerate()
        .map(|(i, t)| {
            ListItem::new(format!(
                "{:2}. {} — {}  [{}]",
                i + 1,
                t.name,
                t.artists,
                format_ms(t.duration_ms)
            ))
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(Color::DarkGray))
                .title(" Очередь воспроизведения "),
        )
        .highlight_style(
            Style::default()
                .fg(Color::Black)
                .bg(SPOTIFY_GREEN)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");
    frame.render_stateful_widget(list, area, &mut app.queue_state);
}

fn draw_player_bar(frame: &mut Frame, app: &App, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::DarkGray));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(inner);

    let (is_playing, duration_ms, shuffle, repeat, vol) = match app.playback {
        Some(ref pb) => (
            pb.is_playing,
            pb.track.as_ref().map(|t| t.duration_ms).unwrap_or(0),
            pb.shuffle_state,
            pb.repeat_state.as_str(),
            pb.volume_percent,
        ),
        None => (false, 0, false, "off", 0),
    };

    let progress = app.current_progress_ms();
    let ratio = if duration_ms > 0 {
        (progress as f64 / duration_ms as f64).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let play_icon = if is_playing { "▶" } else { "⏸" };
    let shuffle_str = if shuffle { "🔀 ВКЛ" } else { "🔀 выкл" };
    let repeat_str = match repeat {
        "track" => "🔂 трек",
        "context" => "🔁 всё",
        _ => "🔁 выкл",
    };

    let status_line = Line::from(vec![
        Span::styled(
            format!(" {play_icon}  "),
            Style::default()
                .fg(SPOTIFY_GREEN)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("{} / {}   ", format_ms(progress), format_ms(duration_ms)),
            Style::default().fg(Color::White),
        ),
        Span::styled(
            format!("{shuffle_str}   {repeat_str}   🔊 {vol}%"),
            Style::default().fg(TEXT_MUTED),
        ),
    ]);
    frame.render_widget(Paragraph::new(status_line), rows[0]);

    let gauge = Gauge::default()
        .gauge_style(
            Style::default()
                .fg(SPOTIFY_GREEN)
                .bg(Color::Rgb(45, 45, 45)),
        )
        .ratio(ratio)
        .label("");
    frame.render_widget(gauge, rows[1]);
}

fn draw_footer(frame: &mut Frame, app: &App, area: Rect) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(62), Constraint::Percentage(38)])
        .split(area);

    let help = Paragraph::new(
        " [Space] Пауза  [L] Субтитры  [T] Перевод RU  [n/p] Трек  [+/-] Громк.  [Tab] Вкладки  [/] Поиск  [d] Устр.  [q] Выход",
    )
    .style(Style::default().fg(TEXT_DIM));
    frame.render_widget(help, cols[0]);

    let status = Paragraph::new(format!("{} ", app.status_msg))
        .alignment(Alignment::Right)
        .style(Style::default().fg(TEXT_MUTED));
    frame.render_widget(status, cols[1]);
}

fn draw_devices_modal(frame: &mut Frame, app: &mut App, area: Rect) {
    let popup = centered_rect(54, 45, area);
    frame.render_widget(Clear, popup);

    let items: Vec<ListItem> = if app.devices.is_empty() {
        vec![ListItem::new(
            "Устройства не найдены. Запустите Spotify или librespot.",
        )]
    } else {
        app.devices
            .iter()
            .map(|d| {
                let mark = if d.is_active { "● " } else { "○ " };
                ListItem::new(format!(
                    "{}{} ({}) — {}%",
                    mark, d.name, d.device_type, d.volume_percent
                ))
            })
            .collect()
    };

    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(SPOTIFY_GREEN))
                .style(Style::default().bg(SURFACE_DARK))
                .title(" Устройства Spotify Connect (Enter — выбрать, Esc — закрыть) "),
        )
        .highlight_style(
            Style::default()
                .fg(Color::Black)
                .bg(SPOTIFY_GREEN)
                .add_modifier(Modifier::BOLD),
        );
    frame.render_stateful_widget(list, popup, &mut app.device_state);
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vertical[1])[1]
}

fn format_ms(ms: u64) -> String {
    let total_secs = ms / 1000;
    format!("{}:{:02}", total_secs / 60, total_secs % 60)
}
