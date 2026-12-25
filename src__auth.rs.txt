use crate::config::{load_tokens, save_tokens, TokenStore, REDIRECT_URI};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use rand::Rng;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::time::{SystemTime, UNIX_EPOCH};

const AUTH_URL: &str = "https://accounts.spotify.com/authorize";
const TOKEN_URL: &str = "https://accounts.spotify.com/api/token";
const SCOPES: &str = "user-read-playback-state user-modify-playback-state user-read-currently-playing playlist-read-private playlist-read-collaborative user-library-read";

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn generate_code_verifier() -> String {
    const CHARSET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";
    let mut rng = rand::thread_rng();
    (0..64)
        .map(|_| CHARSET[rng.gen_range(0..CHARSET.len())] as char)
        .collect()
}

fn code_challenge(verifier: &str) -> String {
    let hash = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(hash)
}

pub fn ensure_authenticated(client_id: &str) -> Result<TokenStore, String> {
    if let Some(tokens) = load_tokens() {
        if tokens.expires_at > now_secs() + 60 {
            return Ok(tokens);
        }
        if let Some(ref refresh) = tokens.refresh_token {
            if let Ok(refreshed) = refresh_access_token(client_id, refresh) {
                let _ = save_tokens(&refreshed);
                return Ok(refreshed);
            }
        }
    }

    let tokens = login_pkce(client_id)?;
    save_tokens(&tokens)?;
    Ok(tokens)
}

pub fn refresh_access_token(client_id: &str, refresh_token: &str) -> Result<TokenStore, String> {
    let resp = ureq::post(TOKEN_URL)
        .send_form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("client_id", client_id),
        ])
        .map_err(|e| format!("Ошибка обновления токена: {e}"))?;

    let body: TokenResponse = resp
        .into_json()
        .map_err(|e| format!("Ошибка разбора ответа токена: {e}"))?;

    Ok(TokenStore {
        access_token: body.access_token,
        refresh_token: body.refresh_token.or_else(|| Some(refresh_token.to_string())),
        expires_at: now_secs() + body.expires_in,
    })
}

fn login_pkce(client_id: &str) -> Result<TokenStore, String> {
    let verifier = generate_code_verifier();
    let challenge = code_challenge(&verifier);

    let url = format!(
        "{AUTH_URL}?client_id={}&response_type=code&redirect_uri={}&scope={}&code_challenge_method=S256&code_challenge={}",
        urlencoding::encode(client_id),
        urlencoding::encode(REDIRECT_URI),
        urlencoding::encode(SCOPES),
        urlencoding::encode(&challenge),
    );

    let listener = TcpListener::bind("127.0.0.1:8888")
        .map_err(|e| format!("Не удалось открыть порт 8888 для OAuth callback: {e}"))?;

    println!("Открываю браузер для входа в Spotify...");
    println!("Если браузер не открылся, перейдите по ссылке:\n{url}\n");
    let _ = open::that(&url);

    let (mut stream, _) = listener
        .accept()
        .map_err(|e| format!("Ошибка ожидания callback: {e}"))?;

    let mut reader = BufReader::new(&stream);
    let mut request_line = String::new();
    reader
        .read_line(&mut request_line)
        .map_err(|e| format!("Ошибка чтения запроса: {e}"))?;

    let code = extract_query_param(&request_line, "code")
        .ok_or_else(|| "Авторизация отменена или не получен код от Spotify".to_string())?;

    let html = "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<html><body style='background:#121212;color:#1DB954;font-family:sans-serif;text-align:center;padding-top:80px'><h1>Готово!</h1><p style='color:#fff'>Можно закрыть эту вкладку и вернуться в терминал.</p></body></html>";
    let _ = stream.write_all(html.as_bytes());
    let _ = stream.flush();

    let resp = ureq::post(TOKEN_URL)
        .send_form(&[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", REDIRECT_URI),
            ("client_id", client_id),
            ("code_verifier", &verifier),
        ])
        .map_err(|e| format!("Ошибка обмена кода на токен: {e}"))?;

    let body: TokenResponse = resp
        .into_json()
        .map_err(|e| format!("Ошибка JSON токена: {e}"))?;

    Ok(TokenStore {
        access_token: body.access_token,
        refresh_token: body.refresh_token,
        expires_at: now_secs() + body.expires_in,
    })
}

fn extract_query_param(request_line: &str, key: &str) -> Option<String> {
    let path = request_line.split_whitespace().nth(1)?;
    let query = path.split('?').nth(1)?;
    for pair in query.split('&') {
        let mut parts = pair.splitn(2, '=');
        if parts.next()? == key {
            return parts.next().map(|v| {
                urlencoding::decode(v)
                    .map(|s| s.into_owned())
                    .unwrap_or_else(|_| v.to_string())
            });
        }
    }
    None
}
