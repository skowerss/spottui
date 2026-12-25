use serde::Deserialize;

#[derive(Debug, Clone)]
pub struct LyricLine {
    pub time_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone)]
pub enum LyricsData {
    Synced(Vec<LyricLine>),
    Plain(Vec<String>),
    NotFound,
}

impl LyricsData {
    pub fn raw_lines(&self) -> Vec<String> {
        match self {
            LyricsData::Synced(lines) => lines.iter().map(|l| l.text.clone()).collect(),
            LyricsData::Plain(lines) => lines.clone(),
            LyricsData::NotFound => Vec::new(),
        }
    }
}

#[derive(Debug, Deserialize)]
struct LrcLibResponse {
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
    #[serde(rename = "plainLyrics")]
    plain_lyrics: Option<String>,
    instrumental: Option<bool>,
}

pub fn fetch_lyrics(artist: &str, track: &str, album: &str, duration_ms: u64) -> LyricsData {
    let duration_sec = duration_ms / 1000;
    let url = format!(
        "https://lrclib.net/api/get?artist_name={}&track_name={}&album_name={}&duration={}",
        urlencoding::encode(artist),
        urlencoding::encode(track),
        urlencoding::encode(album),
        duration_sec
    );

    if let Ok(resp) = ureq::get(&url)
        .set("User-Agent", "spottui/0.1.0 (https://github.com/spottui)")
        .call()
    {
        if let Ok(data) = resp.into_json::<LrcLibResponse>() {
            if let Some(parsed) = parse_response(data) {
                return parsed;
            }
        }
    }

    // Fallback: search by query if exact signature didn't match
    let query = format!("{artist} {track}");
    let search_url = format!(
        "https://lrclib.net/api/search?q={}",
        urlencoding::encode(&query)
    );
    if let Ok(resp) = ureq::get(&search_url)
        .set("User-Agent", "spottui/0.1.0 (https://github.com/spottui)")
        .call()
    {
        if let Ok(list) = resp.into_json::<Vec<LrcLibResponse>>() {
            for item in list {
                if let Some(parsed) = parse_response(item) {
                    return parsed;
                }
            }
        }
    }

    LyricsData::NotFound
}

/// Translates lyric lines to Russian on demand via lightweight HTTP (~0 extra RAM).
pub fn translate_lines_to_ru(lines: &[String]) -> Result<Vec<String>, String> {
    if lines.is_empty() {
        return Ok(Vec::new());
    }

    let mut result = vec![String::new(); lines.len()];
    let mut chunk_indices: Vec<usize> = Vec::new();
    let mut chunk_text = String::new();

    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed == "♪" || trimmed == "♪ Инструментальный трек ♪" {
            continue;
        }

        if !chunk_text.is_empty() && chunk_text.len() + trimmed.len() + 1 > 900 {
            translate_chunk(&chunk_text, &chunk_indices, &mut result)?;
            chunk_indices.clear();
            chunk_text.clear();
        }

        if !chunk_text.is_empty() {
            chunk_text.push('\n');
        }
        chunk_text.push_str(trimmed);
        chunk_indices.push(idx);
    }

    if !chunk_indices.is_empty() {
        translate_chunk(&chunk_text, &chunk_indices, &mut result)?;
    }

    Ok(result)
}

fn translate_chunk(
    text: &str,
    indices: &[usize],
    out: &mut [String],
) -> Result<(), String> {
    let url = format!(
        "https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl=ru&dt=t&q={}",
        urlencoding::encode(text)
    );

    let resp = ureq::get(&url)
        .set("User-Agent", "spottui/0.1.0")
        .call()
        .map_err(|e| format!("Ошибка перевода: {e}"))?;

    let json: serde_json::Value = resp
        .into_json()
        .map_err(|e| format!("Ошибка ответа переводчика: {e}"))?;

    let mut translated = String::new();
    if let Some(segments) = json.get(0).and_then(|v| v.as_array()) {
        for seg in segments {
            if let Some(part) = seg.get(0).and_then(|v| v.as_str()) {
                translated.push_str(part);
            }
        }
    }

    for (pos, line) in translated.lines().enumerate() {
        if let Some(&orig_idx) = indices.get(pos) {
            out[orig_idx] = line.trim().to_string();
        }
    }

    Ok(())
}

fn parse_response(data: LrcLibResponse) -> Option<LyricsData> {
    if data.instrumental.unwrap_or(false) {
        return Some(LyricsData::Plain(vec!["♪ Инструментальный трек ♪".to_string()]));
    }
    if let Some(synced) = data.synced_lyrics {
        let lines = parse_lrc(&synced);
        if !lines.is_empty() {
            return Some(LyricsData::Synced(lines));
        }
    }
    if let Some(plain) = data.plain_lyrics {
        let lines: Vec<String> = plain.lines().map(|l| l.to_string()).collect();
        if !lines.is_empty() {
            return Some(LyricsData::Plain(lines));
        }
    }
    None
}

pub fn parse_lrc(raw: &str) -> Vec<LyricLine> {
    let mut result = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('[') {
            continue;
        }
        if let Some(end_bracket) = trimmed.find(']') {
            let tag = &trimmed[1..end_bracket];
            let text = trimmed[end_bracket + 1..].trim().to_string();
            if let Some(ms) = parse_timestamp(tag) {
                result.push(LyricLine {
                    time_ms: ms,
                    text: if text.is_empty() { "♪".to_string() } else { text },
                });
            }
        }
    }
    result.sort_by_key(|l| l.time_ms);
    result
}

fn parse_timestamp(tag: &str) -> Option<u64> {
    let mut parts = tag.split(':');
    let mins: u64 = parts.next()?.parse().ok()?;
    let sec_part = parts.next()?;
    let mut sec_split = sec_part.split('.');
    let secs: u64 = sec_split.next()?.parse().ok()?;
    let frac_str = sec_split.next().unwrap_or("0");
    let ms: u64 = match frac_str.len() {
        0 => 0,
        1 => frac_str.parse::<u64>().ok()? * 100,
        2 => frac_str.parse::<u64>().ok()? * 10,
        _ => frac_str[..3].parse::<u64>().ok()?,
    };
    Some((mins * 60 + secs) * 1000 + ms)
}

pub fn active_line_index(lines: &[LyricLine], progress_ms: u64) -> Option<usize> {
    if lines.is_empty() {
        return None;
    }
    let mut active = None;
    for (idx, line) in lines.iter().enumerate() {
        if line.time_ms <= progress_ms + 250 {
            active = Some(idx);
        } else {
            break;
        }
    }
    active
}
