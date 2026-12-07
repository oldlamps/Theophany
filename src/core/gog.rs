use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::core::models::Rom;

const GOG_CLIENT_ID: &str = "46899977096215655";
const GOG_CLIENT_SECRET: &str = "9d85c43b1482497dbbce61f6e4aa173a433796eeae2ca8c5f6129f2dc4de46d9";

/// Strips ANSI escape codes from a string.
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for nc in chars.by_ref() {
                    if nc.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct GogGame {
    pub id: String,
    pub slug: String,
    pub title: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GogWishlistItem {
    pub title: String,
    pub url: String,
    pub platforms: Vec<String>,
    pub price: String,
    pub has_discount: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GogSyncDirection {
    Pull,
    Push,
    Both,
}

pub struct GogDownloader;

impl GogDownloader {
    /// Finds the `gogdl` binary.
    pub fn find_binary() -> Option<PathBuf> {
        let is_flatpak = Path::new("/.flatpak-info").exists();

        if is_flatpak {
            let fp_binary = PathBuf::from("/app/bin/gogdl");
            if fp_binary.exists() {
                return Some(fp_binary);
            }
            let tools_binary = crate::core::paths::get_tools_dir().join("gogdl");
            if tools_binary.exists() {
                return Some(tools_binary);
            }
            log::error!("[Gogdl] Running inside Flatpak but no gogdl binary found.");
            return None;
        }

        let internal = crate::core::paths::get_tools_dir().join("gogdl");
        if internal.exists() {
            return Some(internal);
        }

        if let Ok(path) = which::which("gogdl") {
            return Some(path);
        }

        None
    }

    /// Returns the isolated `gog_auth.json` path inside Theophany's config directory.
    pub fn get_auth_config_path() -> PathBuf {
        crate::core::paths::get_config_dir().join("gog_auth.json")
    }

    fn get_save_timestamps_path() -> PathBuf {
        crate::core::paths::get_config_dir().join("gog_save_ts.json")
    }

    /// Builds a base `gogdl` command with `--auth-config-path` and unbuffered Python output.
    fn build_command(binary: &Path) -> Command {
        let mut cmd = Command::new(binary);
        cmd.env("PYTHONUNBUFFERED", "1")
            .arg("--auth-config-path")
            .arg(Self::get_auth_config_path());
        cmd
    }

    /// Checks whether valid GOG OAuth credentials exist in `gog_auth.json`.
    pub fn is_authenticated() -> bool {
        let auth_path = Self::get_auth_config_path();
        if !auth_path.exists() {
            return false;
        }
        let Ok(content) = std::fs::read_to_string(&auth_path) else {
            return false;
        };
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) else {
            return false;
        };
        Self::extract_token_obj(&json)
            .and_then(|obj| obj.get("refresh_token").or_else(|| obj.get("access_token")))
            .and_then(|v| v.as_str())
            .is_some_and(|s| !s.is_empty())
    }

    /// Extracts the token object from `gog_auth.json` (either under `GOG_CLIENT_ID` or top-level).
    fn extract_token_obj(json: &serde_json::Value) -> Option<&serde_json::Map<String, serde_json::Value>> {
        json.get(GOG_CLIENT_ID)
            .and_then(|v| v.as_object())
            .or_else(|| json.as_object())
    }

    /// Returns the GOG OAuth login URL to open in the user's browser.
    pub fn get_auth_url() -> anyhow::Result<String> {
        let _ = Self::find_binary()
            .ok_or_else(|| anyhow::anyhow!("gogdl binary not found"))?;
        Ok(format!(
            "https://auth.gog.com/auth?client_id={}&redirect_uri=https%3A%2F%2Fembed.gog.com%2Fon_login_success%3Forigin%3Dclient&response_type=code&layout=client2",
            GOG_CLIENT_ID
        ))
    }

    /// Extracts the OAuth authorization code from a redirect URL or raw code string,
    /// then authenticates via `gogdl auth --code <code>`.
    pub fn authenticate(redirect_url: &str) -> anyhow::Result<()> {
        let binary = Self::find_binary()
            .ok_or_else(|| anyhow::anyhow!("gogdl binary not found"))?;

        let trimmed = redirect_url.trim();
        let code = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            let parsed = url::Url::parse(trimmed)
                .map_err(|e| anyhow::anyhow!("Invalid redirect URL: {}", e))?;
            parsed
                .query_pairs()
                .find(|(k, _)| k == "code")
                .map(|(_, v)| v.into_owned())
                .ok_or_else(|| anyhow::anyhow!("Redirect URL does not contain a 'code' parameter"))?
        } else if let Some(idx) = trimmed.find("code=") {
            let rest = &trimmed[idx + 5..];
            rest.split('&').next().unwrap_or("").to_string()
        } else {
            trimmed.to_string()
        };

        if code.is_empty() {
            return Err(anyhow::anyhow!("Empty authorization code"));
        }

        if let Some(parent) = Self::get_auth_config_path().parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        let output = Self::build_command(&binary)
            .arg("auth")
            .arg("--code")
            .arg(&code)
            .output()?;

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            let out = String::from_utf8_lossy(&output.stdout);
            return Err(anyhow::anyhow!("gogdl auth failed: {} {}", err, out));
        }

        if Self::is_authenticated() {
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "gogdl still reports not authenticated after login attempt."
            ))
        }
    }

    /// Logs out by removing Theophany's `gog_auth.json`.
    pub fn logout() -> anyhow::Result<()> {
        let auth_path = Self::get_auth_config_path();
        if auth_path.exists() {
            std::fs::remove_file(&auth_path)?;
            log::info!("[Gogdl] Removed {}", auth_path.display());
        }
        Ok(())
    }

    /// Returns `(access_token, refresh_token, user_id)` for Comet, refreshing if expired.
    pub fn get_comet_credentials() -> anyhow::Result<(String, String, String)> {
        let access_token = Self::get_access_token()?;
        let content = std::fs::read_to_string(Self::get_auth_config_path())?;
        let root: serde_json::Value = serde_json::from_str(&content)?;
        let obj = Self::extract_token_obj(&root)
            .ok_or_else(|| anyhow::anyhow!("Invalid gog_auth.json format"))?;
        let refresh_token = obj
            .get("refresh_token")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let user_id = obj
            .get("user_id")
            .and_then(|v| v.as_str().map(String::from).or_else(|| v.as_u64().map(|n| n.to_string())))
            .unwrap_or_default();
        Ok((access_token, refresh_token, user_id))
    }

    /// Returns a valid GOG OAuth access token, refreshing it if expired.
    fn get_access_token() -> anyhow::Result<String> {
        let auth_path = Self::get_auth_config_path();
        let content = std::fs::read_to_string(&auth_path)
            .map_err(|_| anyhow::anyhow!("Not authenticated with GOG"))?;
        let mut root: serde_json::Value = serde_json::from_str(&content)?;

        let (access_token, refresh_token, expires_in, login_time) = {
            let obj = Self::extract_token_obj(&root)
                .ok_or_else(|| anyhow::anyhow!("Invalid gog_auth.json format"))?;
            let at = obj.get("access_token").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let rt = obj.get("refresh_token").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let exp = obj.get("expires_in").and_then(|v| v.as_u64()).unwrap_or(3600);
            let lt = obj.get("loginTime").and_then(|v| v.as_f64()).unwrap_or(0.0) as u64;
            (at, rt, exp, lt)
        };

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        if !access_token.is_empty() && login_time > 0 && now < login_time + expires_in.saturating_sub(60) {
            return Ok(access_token);
        }

        if refresh_token.is_empty() {
            if !access_token.is_empty() {
                return Ok(access_token);
            }
            return Err(anyhow::anyhow!("No GOG refresh token available"));
        }

        let client = reqwest::blocking::Client::new();
        let resp = client
            .get("https://auth.gog.com/token")
            .query(&[
                ("client_id", GOG_CLIENT_ID),
                ("client_secret", GOG_CLIENT_SECRET),
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token.as_str()),
            ])
            .send()?;

        if !resp.status().is_success() {
            return Err(anyhow::anyhow!("Failed to refresh GOG token: HTTP {}", resp.status()));
        }

        let mut new_data: serde_json::Value = resp.json()?;
        if let Some(obj) = new_data.as_object_mut() {
            obj.insert("loginTime".to_string(), serde_json::json!(now));
        }

        let new_at = new_data
            .get("access_token")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow::anyhow!("Refreshed GOG response missing access_token"))?
            .to_string();

        if root.get(GOG_CLIENT_ID).is_some() {
            root[GOG_CLIENT_ID] = new_data;
        } else {
            root = new_data;
        }
        let _ = std::fs::write(&auth_path, serde_json::to_string_pretty(&root)?);

        Ok(new_at)
    }

    /// Lists all owned GOG games via GOG's authenticated account API.
    pub fn list_games() -> anyhow::Result<Vec<GogGame>> {
        let token = Self::get_access_token()?;
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()?;

        let mut games = Vec::new();
        let mut page = 1u32;

        loop {
            let url = format!(
                "https://embed.gog.com/account/getFilteredProducts?mediaType=1&page={}",
                page
            );
            let resp = client.get(&url).bearer_auth(&token).send()?;
            if !resp.status().is_success() {
                return Err(anyhow::anyhow!(
                    "Failed to fetch GOG library (page {}): HTTP {}",
                    page,
                    resp.status()
                ));
            }

            let data: serde_json::Value = resp.json()?;
            if let Some(products) = data.get("products").and_then(|p| p.as_array()) {
                for prod in products {
                    let id = prod
                        .get("id")
                        .and_then(|v| v.as_u64().map(|n| n.to_string()).or_else(|| v.as_str().map(String::from)))
                        .unwrap_or_default();
                    if id.is_empty() {
                        continue;
                    }
                    let title = prod.get("title").and_then(|v| v.as_str()).map(String::from);
                    let slug = prod
                        .get("slug")
                        .and_then(|v| v.as_str())
                        .map(String::from)
                        .unwrap_or_else(|| id.clone());

                    games.push(GogGame { id, slug, title });
                }
            }

            let total_pages = data
                .get("totalPages")
                .and_then(|v| v.as_u64())
                .unwrap_or(1) as u32;
            if page >= total_pages {
                break;
            }
            page += 1;
        }

        log::info!("[Gogdl] Found {} games in GOG library", games.len());
        Ok(games)
    }

    /// Lists the user's GOG wishlist via GOG's authenticated account API.
    pub fn list_wishlist() -> anyhow::Result<Vec<GogWishlistItem>> {
        let token = Self::get_access_token()?;
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()?;

        let mut items = Vec::new();
        let mut page = 1u32;

        loop {
            let url = format!(
                "https://embed.gog.com/account/wishlist/search?mediaType=1&page={}",
                page
            );
            let resp = client.get(&url).bearer_auth(&token).send()?;
            if !resp.status().is_success() {
                return Err(anyhow::anyhow!(
                    "Failed to fetch GOG wishlist (page {}): HTTP {}",
                    page,
                    resp.status()
                ));
            }

            let data: serde_json::Value = resp.json()?;
            if let Some(products) = data.get("products").and_then(|p| p.as_array()) {
                for prod in products {
                    let title = prod
                        .get("title")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    if title.is_empty() {
                        continue;
                    }

                    let rel_url = prod.get("url").and_then(|v| v.as_str()).unwrap_or("");
                    let full_url = if rel_url.starts_with("http") {
                        rel_url.to_string()
                    } else if !rel_url.is_empty() {
                        format!("https://www.gog.com{}", rel_url)
                    } else {
                        String::new()
                    };

                    let mut platforms = Vec::new();
                    if let Some(works) = prod.get("worksOn").and_then(|w| w.as_object()) {
                        for (os_name, supported) in works {
                            if supported.as_bool().unwrap_or(false) {
                                platforms.push(os_name.clone());
                            }
                        }
                    }

                    let price_obj = prod.get("price");
                    let amount = price_obj
                        .and_then(|p| p.get("amount"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let symbol = price_obj
                        .and_then(|p| p.get("symbol"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("$");
                    let is_free = price_obj
                        .and_then(|p| p.get("isFree"))
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let has_discount = price_obj
                        .and_then(|p| p.get("isDiscounted"))
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);

                    let price = if is_free {
                        "Free".to_string()
                    } else if !amount.is_empty() {
                        format!("{}{}", symbol, amount)
                    } else {
                        String::new()
                    };

                    items.push(GogWishlistItem {
                        title,
                        url: full_url,
                        platforms,
                        price,
                        has_discount,
                    });
                }
            }

            let total_pages = data
                .get("totalPages")
                .and_then(|v| v.as_u64())
                .unwrap_or(1) as u32;
            if page >= total_pages {
                break;
            }
            page += 1;
        }

        log::info!("[Gogdl] Found {} items in GOG wishlist", items.len());
        Ok(items)
    }

    /// Queries `gogdl info` for Windows and Linux download sizes, returning JSON.
    pub fn get_game_info(game_id: &str) -> anyhow::Result<String> {
        let binary = Self::find_binary()
            .ok_or_else(|| anyhow::anyhow!("gogdl binary not found"))?;

        let windows_size = Self::query_platform_size(&binary, game_id, "windows").unwrap_or(0);
        let linux_size = Self::query_platform_size(&binary, game_id, "linux").unwrap_or(0);

        let primary_size = if windows_size > 0 { windows_size } else { linux_size };
        Ok(serde_json::json!({
            "windows_size": windows_size,
            "linux_size": linux_size,
            "size": primary_size,
        })
        .to_string())
    }

    fn query_platform_size(binary: &Path, game_id: &str, platform: &str) -> anyhow::Result<u64> {
        let output = Self::build_command(binary)
            .arg("info")
            .arg(game_id)
            .arg("--platform")
            .arg(platform)
            .output()?;

        if !output.status.success() {
            return Ok(0);
        }

        let raw = String::from_utf8_lossy(&output.stdout);
        let json_start = match raw.find('{') {
            Some(idx) => idx,
            None => return Ok(0),
        };
        let json: serde_json::Value = serde_json::from_str(&raw[json_start..])?;
        Ok(Self::extract_gogdl_info_size(&json))
    }

    /// Extracts download size (in bytes) from `gogdl info` JSON output.
    fn extract_gogdl_info_size(json: &serde_json::Value) -> u64 {
        if let Some(size_obj) = json.get("size") {
            if let Some(n) = size_obj.as_u64() {
                return n;
            }
            if let Some(map) = size_obj.as_object() {
                // `gogdl info` returns `{ "en": { "download_size": ..., "disk_size": ... }, ... }`
                if let Some(en) = map
                    .get("en")
                    .or_else(|| map.get("en-US"))
                    .or_else(|| map.get("English"))
                    .or_else(|| map.values().next())
                {
                    if let Some(dl) = en.get("download_size").and_then(|v| v.as_u64()) {
                        return dl;
                    }
                    if let Some(disk) = en.get("disk_size").and_then(|v| v.as_u64()) {
                        return disk;
                    }
                }
            }
        }

        json.get("download_size")
            .or_else(|| json.get("disk_size"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
    }

    pub fn to_rom(game: &GogGame) -> Rom {
        let title = game.title.clone().unwrap_or_else(|| game.slug.clone());

        Rom {
            id: format!("gog-{}", game.id),
            platform_id: "gog".to_string(),
            path: format!("/gog/{}", game.id),
            filename: format!("{}.gog", game.id),
            file_size: 0,
            hash_sha1: None,
            title: Some(title),
            region: None,
            platform_name: Some("GOG".to_string()),
            platform_type: Some("gog".to_string()),
            boxart_path: None,
            date_added: None,
            play_count: Some(0),
            total_play_time: Some(0),
            last_played: None,
            platform_icon: Some("gog".to_string()),
            is_favorite: Some(false),
            genre: None,
            developer: None,
            publisher: None,
            rating: None,
            tags: None,
            icon_path: None,
            background_path: None,
            release_date: None,
            description: None,
            is_installed: Some(false),
            cloud_saves_supported: None,
            resources: None,
        }
    }

    /// Removes `gogdl`'s cached manifest for `game_id` so a fresh `download` won't
    /// mistakenly report "Nothing to do" when game files are missing on disk.
    pub fn remove_manifest(game_id: &str) {
        let cfg_home = std::env::var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
                PathBuf::from(home).join(".config")
            });
        let manifest_path = cfg_home.join("heroic_gogdl").join("manifests").join(game_id);
        if manifest_path.exists() {
            if let Err(e) = std::fs::remove_file(&manifest_path) {
                log::warn!("[Gogdl] Failed to remove manifest {:?}: {}", manifest_path, e);
            } else {
                log::info!("[Gogdl] Removed stale manifest {:?}", manifest_path);
            }
        }
        Self::clear_save_timestamps(game_id);
    }

    fn clear_save_timestamps(game_id: &str) {
        let mut timestamps = Self::load_save_timestamps();
        let prefix = format!("{}:", game_id);
        let before = timestamps.len();
        timestamps.retain(|k, _| !k.starts_with(&prefix));
        if timestamps.len() != before {
            Self::save_save_timestamps(&timestamps);
        }
    }

    /// Spawns `gogdl download` to install a GOG game.
    /// `gogdl` creates the game's Galaxy `installDirectory` subfolder inside `--path`.
    pub fn install_game(
        game_id: &str,
        install_path: &str,
        platform: &str,
        skip_dlcs: bool,
    ) -> anyhow::Result<std::process::Child> {
        let binary = Self::find_binary()
            .ok_or_else(|| anyhow::anyhow!("gogdl binary not found"))?;

        Self::remove_manifest(game_id);

        let base_dir = crate::core::paths::expand_home(install_path);
        std::fs::create_dir_all(&base_dir).ok();

        let mut cmd = Self::build_command(&binary);
        cmd.arg("download")
            .arg(game_id)
            .arg("--path")
            .arg(&base_dir)
            .arg("--platform")
            .arg(platform);

        if skip_dlcs {
            cmd.arg("--skip-dlcs");
        } else {
            cmd.arg("--with-dlcs");
        }

        cmd.stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());

        cmd.spawn()
            .map_err(|e| anyhow::anyhow!("Failed to spawn gogdl: {}", e))
    }

    /// Extracts progress percentage (`0.0..=1.0`), `dl_rate`, `disk_rate`, and `eta`
    /// from a `gogdl download` output line, updating the caller's running state.
    pub fn parse_install_progress_line(
        line: &str,
        last_progress: &mut f32,
        last_dl: &mut String,
        last_disk: &mut String,
        last_eta: &mut String,
    ) -> Option<String> {
        let clean = strip_ansi(line.trim());
        if clean.is_empty() {
            return None;
        }

        let mut updated = false;

        if let Some(p) = Self::extract_percent(&clean) {
            *last_progress = (p / 100.0).clamp(0.0, 1.0);
            updated = true;
        }

        if let Some(eta_val) = Self::extract_field(&clean, &["ETA:"]) {
            let tok = eta_val.split_whitespace().next().unwrap_or("");
            if !tok.is_empty() {
                *last_eta = format!("ETA: {}", tok);
                updated = true;
            }
        }

        if let Some(dl_val) = Self::extract_field(
            &clean,
            &["Download speed:", "Download:", "Download\t-", "Download -", "DL:"],
        ) {
            if let Some(rate) = Self::extract_rate(&dl_val) {
                *last_dl = format!("DL: {}", rate);
                updated = true;
            }
        }

        if let Some(disk_val) = Self::extract_field(
            &clean,
            &["Disk write speed:", "Disk speed:", "Disk:", "Disk\t-", "Disk -"],
        ) {
            if let Some(rate) = Self::extract_rate(&disk_val) {
                *last_disk = format!("Disk: {}", rate);
                updated = true;
            }
        }

        if !updated {
            return None;
        }

        let mut status = serde_json::Map::new();
        status.insert("progress".to_string(), serde_json::json!(*last_progress));
        if !last_dl.is_empty() {
            status.insert("dl_rate".to_string(), serde_json::json!(last_dl));
        }
        if !last_disk.is_empty() {
            status.insert("disk_rate".to_string(), serde_json::json!(last_disk));
        }
        if !last_eta.is_empty() {
            status.insert("eta".to_string(), serde_json::json!(last_eta));
        }
        status.insert(
            "raw_line".to_string(),
            serde_json::json!(clean.chars().take(120).collect::<String>()),
        );

        Some(serde_json::Value::Object(status).to_string())
    }

    fn extract_field<'a>(s: &'a str, prefixes: &[&str]) -> Option<&'a str> {
        for prefix in prefixes {
            if let Some(i) = s.find(prefix) {
                let rest = s[i + prefix.len()..].trim_start_matches(|c: char| c == ' ' || c == '\t' || c == '-');
                return Some(rest.trim());
            }
        }
        None
    }

    fn extract_rate(s: &str) -> Option<String> {
        let mut parts = s.split_whitespace();
        let num_str = parts.next()?;
        let unit = parts.next()?;
        if !unit.contains("/s") {
            return None;
        }
        let num: f64 = num_str.parse().ok()?;
        let mib = if unit.eq_ignore_ascii_case("GiB/s") || unit.eq_ignore_ascii_case("GB/s") {
            num * 1024.0
        } else if unit.eq_ignore_ascii_case("KiB/s") || unit.eq_ignore_ascii_case("KB/s") {
            num / 1024.0
        } else if unit.eq_ignore_ascii_case("B/s") {
            num / (1024.0 * 1024.0)
        } else {
            num
        };
        Some(format!("{:.2} MiB/s", mib))
    }

    fn extract_percent(s: &str) -> Option<f32> {
        let mut iter = s.char_indices().peekable();
        while let Some((i, c)) = iter.next() {
            if c.is_ascii_digit() || c == '.' {
                let start = i;
                let mut end = i + c.len_utf8();
                while let Some(&(j, nc)) = iter.peek() {
                    if nc.is_ascii_digit() || nc == '.' {
                        end = j + nc.len_utf8();
                        iter.next();
                    } else {
                        break;
                    }
                }
                if matches!(iter.peek(), Some(&(_, '%'))) {
                    if let Ok(v) = s[start..end].parse::<f32>() {
                        return Some(v);
                    }
                }
            }
        }
        None
    }

    /// Finds `(game_dir, primary_exe_path)` by locating `goggame-<id>.info` (or any `*.info`)
    /// in `search_dir` or up to 3 levels deep inside it.
    pub fn find_game_dir_and_exe(search_dir: &str, game_id: Option<&str>) -> Option<(String, String)> {
        let dir = Path::new(search_dir);
        if !dir.is_dir() {
            return None;
        }

        let target_filename = game_id.map(|id| format!("goggame-{}.info", id));

        for entry in walkdir::WalkDir::new(dir)
            .max_depth(3)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            let p = entry.path();
            if !p.is_file() || p.extension().is_none_or(|e| e != "info") {
                continue;
            }
            if let Some(ref expected) = target_filename {
                if p.file_name().and_then(|n| n.to_str()) != Some(expected.as_str()) {
                    continue;
                }
            }

            if let Some(exe) = Self::parse_exe_from_info_file(p) {
                let game_dir = p.parent().unwrap_or(dir).to_string_lossy().to_string();
                return Some((game_dir, exe));
            }
        }
        None
    }

    fn parse_exe_from_info_file(info_file: &Path) -> Option<String> {
        let dir = info_file.parent()?;
        let content = std::fs::read_to_string(info_file).ok()?;
        let json = serde_json::from_str::<serde_json::Value>(&content).ok()?;
        let tasks = json.get("playTasks").and_then(|t| t.as_array())?;

        let mut best_exe = None;
        for task in tasks {
            let is_primary = task.get("isPrimary").and_then(|p| p.as_bool()).unwrap_or(false);
            let category = task.get("category").and_then(|c| c.as_str()).unwrap_or("");
            let path_opt = task.get("path").and_then(|p| p.as_str());

            if let Some(path_str) = path_opt {
                if is_primary && (category == "game" || category == "launcher") {
                    best_exe = Some(path_str.to_string());
                    break;
                } else if best_exe.is_none() && (category == "game" || category == "launcher") {
                    best_exe = Some(path_str.to_string());
                }
            }
        }

        best_exe.map(|rel| {
            let clean_rel = rel.replace('\\', "/");
            dir.join(clean_rel.trim_start_matches('/'))
                .to_string_lossy()
                .to_string()
        })
    }

    /// Finds the primary executable from a GOG `.info` manifest in `game_dir`.
    pub fn find_exe_from_info_dir(game_dir: &str) -> Option<String> {
        Self::find_game_dir_and_exe(game_dir, None).map(|(_, exe)| exe)
    }

    /// Reads `clientId` from `goggame-<game_id>.info` (or any `*.info`),
    /// walking upward up to 4 levels if the executable is in a subfolder (e.g. `Binaries/`).
    pub fn read_client_id_from_dir(game_id: &str, game_dir: Option<&str>) -> Option<String> {
        let mut dir = Path::new(game_dir?).to_path_buf();
        let exact_name = format!("goggame-{}.info", game_id);

        for _ in 0..4 {
            if dir.is_dir() {
                let exact = dir.join(&exact_name);
                let info_path = if exact.is_file() {
                    Some(exact)
                } else {
                    std::fs::read_dir(&dir)
                        .ok()
                        .and_then(|rd| {
                            rd.filter_map(|e| e.ok())
                                .map(|e| e.path())
                                .find(|p| p.is_file() && p.extension().is_some_and(|e| e == "info"))
                        })
                };

                if let Some(p) = info_path {
                    if let Ok(content) = std::fs::read_to_string(p) {
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) {
                            if let Some(cid) = json
                                .get("clientId")
                                .and_then(|v| v.as_str())
                                .filter(|s| !s.is_empty())
                            {
                                return Some(cid.to_string());
                            }
                        }
                    }
                }
            }
            dir = dir.parent()?.to_path_buf();
        }
        None
    }

    /// Fetches cloud save locations `(name, location_template)` from GOG's remote-config API.
    fn get_cloud_save_locations(
        game_id: &str,
        game_dir: Option<&str>,
        platform: &str,
    ) -> anyhow::Result<Vec<(String, String)>> {
        let client_id = Self::read_client_id_from_dir(game_id, game_dir)
            .ok_or_else(|| anyhow::anyhow!("Could not find clientId in goggame-{}.info (is the game installed?)", game_id))?;

        let url = format!(
            "https://remote-config.gog.com/components/galaxy_client/clients/{}?component_version=2.0.45",
            client_id
        );
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()?;
        let resp = client.get(&url).send()?;
        if !resp.status().is_success() {
            return Err(anyhow::anyhow!(
                "Failed to fetch GOG cloud save config: HTTP {}",
                resp.status()
            ));
        }

        let json: serde_json::Value = resp.json()?;
        let os_key = if platform.eq_ignore_ascii_case("linux") {
            "Linux"
        } else {
            "Windows"
        };

        let locations = json
            .get("content")
            .and_then(|c| c.get(os_key))
            .and_then(|os| os.get("cloudStorage"))
            .and_then(|cs| cs.get("locations"))
            .and_then(|l| l.as_array())
            .cloned()
            .unwrap_or_default();

        let mut out = Vec::new();
        for loc in locations {
            let name = loc.get("name").and_then(|v| v.as_str()).unwrap_or("saves").to_string();
            if let Some(path_tmpl) = loc.get("location").and_then(|v| v.as_str()) {
                out.push((name, path_tmpl.to_string()));
            }
        }
        Ok(out)
    }

    /// Resolves a GOG Galaxy save location template against a Wine prefix or host Linux home.
    fn resolve_save_location(template: &str, prefix: Option<&str>, game_dir: Option<&str>) -> Option<PathBuf> {
        let mut s = template.trim().replace('\\', "/");

        if let Some(gdir) = game_dir {
            s = s.replace("<?INSTALL?>", gdir.trim_end_matches('/'));
        }

        if let Some(pfx) = prefix {
            let expanded_pfx = crate::core::paths::expand_home(pfx);
            let drive_c = expanded_pfx.join("drive_c");
            let user_dir = if drive_c.join("users/steamuser").exists() {
                drive_c.join("users/steamuser")
            } else {
                let current_user = std::env::var("USER").unwrap_or_else(|_| "steamuser".to_string());
                let candidate = drive_c.join("users").join(&current_user);
                if candidate.exists() {
                    candidate
                } else {
                    drive_c.join("users/steamuser")
                }
            };

            let u = user_dir.to_string_lossy();
            let pub_docs = drive_c.join("users/Public/Documents");
            s = s
                .replace("<?APPLICATION_DATA_ROAMING?>", &format!("{}/AppData/Roaming", u))
                .replace("<?APPLICATION_DATA_LOCAL?>", &format!("{}/AppData/Local", u))
                .replace("<?APPLICATION_DATA_LOCAL_LOW?>", &format!("{}/AppData/LocalLow", u))
                .replace("<?DOCUMENTS?>", &format!("{}/Documents", u))
                .replace("<?SAVED_GAMES?>", &format!("{}/Saved Games", u))
                .replace("<?PUBLIC_DOCUMENTS?>", &pub_docs.to_string_lossy())
                .replace("<?USER_PROFILE?>", &u);
        } else {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
            let data_home = std::env::var("XDG_DATA_HOME").unwrap_or_else(|_| format!("{}/.local/share", home));
            let cfg_home = std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| format!("{}/.config", home));
            s = s
                .replace("<?HOME?>", &home)
                .replace("$HOME", &home)
                .replace("$XDG_DATA_HOME", &data_home)
                .replace("$XDG_CONFIG_HOME", &cfg_home);
        }

        if s.contains("<?") {
            return None;
        }
        Some(PathBuf::from(s))
    }

    fn load_save_timestamps() -> HashMap<String, String> {
        let path = Self::get_save_timestamps_path();
        let Ok(content) = std::fs::read_to_string(path) else {
            return HashMap::new();
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) else {
            return HashMap::new();
        };
        let mut out = HashMap::new();
        if let Some(obj) = val.as_object() {
            for (k, v) in obj {
                if let Some(s) = v.as_str() {
                    out.insert(k.clone(), s.to_string());
                } else if let Some(n) = v.as_u64() {
                    out.insert(k.clone(), n.to_string());
                } else if let Some(f) = v.as_f64() {
                    out.insert(k.clone(), f.to_string());
                }
            }
        }
        out
    }

    fn save_save_timestamps(map: &HashMap<String, String>) {
        let path = Self::get_save_timestamps_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(map) {
            let _ = std::fs::write(path, json);
        }
    }

    /// Extracts the timestamp printed by `gogdl save-sync` (e.g. `1796625632.440836`).
    fn extract_gogdl_sync_timestamp(output: &str) -> Option<String> {
        for line in output.lines().rev() {
            let trimmed = line.trim();
            // gogdl prints the timestamp either on its own line or right before `[SAVES]`
            let candidate = if let Some(idx) = trimmed.find("[SAVES]") {
                trimmed[..idx].trim()
            } else {
                trimmed
            };
            if !candidate.is_empty()
                && candidate.chars().all(|c| c.is_ascii_digit() || c == '.')
                && candidate.chars().any(|c| c.is_ascii_digit())
            {
                return Some(candidate.to_string());
            }
        }
        None
    }

    /// Syncs GOG cloud saves using `gogdl save-sync`.
    pub fn sync_saves(
        game_id: &str,
        prefix: Option<&str>,
        game_dir: Option<&str>,
        platform: &str,
        direction: GogSyncDirection,
        force: bool,
    ) -> anyhow::Result<String> {
        let binary = Self::find_binary()
            .ok_or_else(|| anyhow::anyhow!("gogdl binary not found"))?;

        let locations = Self::get_cloud_save_locations(game_id, game_dir, platform)?;
        if locations.is_empty() {
            return Err(anyhow::anyhow!("No GOG cloud save locations configured for this game"));
        }

        let mut timestamps = Self::load_save_timestamps();
        let mut synced_count = 0usize;

        for (loc_name, template) in locations {
            let save_path = Self::resolve_save_location(&template, prefix, game_dir)
                .ok_or_else(|| anyhow::anyhow!("Could not resolve cloud save path '{}'", template))?;
            let _ = std::fs::create_dir_all(&save_path);

            let ts_key = format!("{}:{}", game_id, loc_name);
            let save_dir_empty = std::fs::read_dir(&save_path)
                .map(|mut d| d.next().is_none())
                .unwrap_or(true);
            let last_ts = if direction == GogSyncDirection::Pull && save_dir_empty {
                "0".to_string()
            } else {
                timestamps
                    .get(&ts_key)
                    .cloned()
                    .unwrap_or_else(|| "0".to_string())
            };

            let mut cmd = Self::build_command(&binary);
            cmd.arg("save-sync")
                .arg(&save_path)
                .arg(game_id)
                .arg("--ts")
                .arg(&last_ts)
                .arg("--os")
                .arg(platform)
                .arg("--name")
                .arg(&loc_name);

            match direction {
                GogSyncDirection::Pull => {
                    cmd.arg("--skip-upload");
                    if force {
                        cmd.arg("--force-download");
                    }
                }
                GogSyncDirection::Push => {
                    cmd.arg("--skip-download");
                    if force {
                        cmd.arg("--force-upload");
                    }
                }
                GogSyncDirection::Both => {
                    if force {
                        cmd.arg("--force-download");
                        cmd.arg("--force-upload");
                    }
                }
            }

            let output = cmd.output()?;
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let combined = format!("{}\n{}", stdout, stderr);
            log::info!("[Gogdl save-sync] ({} / {}): {}", game_id, loc_name, combined.trim());

            if !output.status.success() {
                return Err(anyhow::anyhow!("gogdl save-sync failed: {}", combined.trim()));
            }

            let new_ts = Self::extract_gogdl_sync_timestamp(&stdout).unwrap_or_else(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs().to_string())
                    .unwrap_or(last_ts)
            });
            timestamps.insert(ts_key, new_ts);
            synced_count += 1;
        }

        Self::save_save_timestamps(&timestamps);

        let action = match direction {
            GogSyncDirection::Pull => "Download",
            GogSyncDirection::Push => "Upload",
            GogSyncDirection::Both => "Sync",
        };
        Ok(format!("{} successful ({} location(s))", action, synced_count))
    }
}
