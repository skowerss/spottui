use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;

pub const REDIRECT_URI: &str = "http://127.0.0.1:8888/callback";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub client_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenStore {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: u64,
}

pub fn config_dir() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("spottui");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

pub fn tokens_path() -> PathBuf {
    config_dir().join("tokens.json")
}

pub fn load_or_prompt_config() -> Result<AppConfig, String> {
    if let Ok(env_id) = std::env::var("SPOTIFY_CLIENT_ID") {
        let trimmed = env_id.trim().to_string();
        if !trimmed.is_empty() {
            return Ok(AppConfig { client_id: trimmed });
        }
    }

    let path = config_path();
    if path.exists() {
        let raw = fs::read_to_string(&path).map_err(|e| format!("Ошибка чтения config.json: {e}"))?;
        if let Ok(cfg) = serde_json::from_str::<AppConfig>(&raw) {
            if !cfg.client_id.trim().is_empty() {
                return Ok(cfg);
            }
        }
    }

    println!("=== Первичная настройка spottui ===");
    println!("Создайте приложение на https://developer.spotify.com/dashboard");
    println!("Добавьте Redirect URI: {REDIRECT_URI}");
    print!("Введите Spotify Client ID: ");
    io::stdout().flush().ok();

    let mut input = String::new();
    io::stdin()
        .read_line(&mut input)
        .map_err(|e| format!("Ошибка ввода: {e}"))?;
    let client_id = input.trim().to_string();
    if client_id.is_empty() {
        return Err("Client ID не может быть пустым".to_string());
    }

    let cfg = AppConfig { client_id };
    let json = serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?;
    fs::write(&path, json).map_err(|e| format!("Не удалось сохранить config.json: {e}"))?;
    Ok(cfg)
}

pub fn load_tokens() -> Option<TokenStore> {
    let raw = fs::read_to_string(tokens_path()).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn save_tokens(tokens: &TokenStore) -> Result<(), String> {
    let json = serde_json::to_string_pretty(tokens).map_err(|e| e.to_string())?;
    fs::write(tokens_path(), json).map_err(|e| format!("Не удалось сохранить токены: {e}"))
}
