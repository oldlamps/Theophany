use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use crate::core::gog::GogDownloader;

pub struct CometWrapper;

impl CometWrapper {
    /// Checks whether `use_comet` is enabled in `settings.json`.
    pub fn is_enabled() -> bool {
        let settings_path = crate::core::paths::get_config_dir().join("settings.json");
        std::fs::read_to_string(settings_path)
            .ok()
            .and_then(|c| serde_json::from_str::<serde_json::Value>(&c).ok())
            .and_then(|j| j.get("use_comet").and_then(|v| v.as_bool()))
            .unwrap_or(false)
    }

    /// Finds the `comet` binary in the tools directory or PATH.
    pub fn find_binary() -> Option<PathBuf> {
        let is_flatpak = Path::new("/.flatpak-info").exists();

        if is_flatpak {
            let fp_binary = PathBuf::from("/app/bin/comet");
            if fp_binary.exists() {
                return Some(fp_binary);
            }
            let tools_binary = crate::core::paths::get_tools_dir().join("comet");
            if tools_binary.exists() {
                return Some(tools_binary);
            }
            log::error!("[Comet] Running inside Flatpak but no comet binary found.");
            return None;
        }

        let internal = crate::core::paths::get_tools_dir().join("comet");
        if internal.exists() {
            return Some(internal);
        }

        if let Ok(path) = which::which("comet") {
            return Some(path);
        }

        None
    }

    fn get_user_cache_path() -> PathBuf {
        crate::core::paths::get_config_dir().join("gog_user.json")
    }

    /// Returns `(galaxy_user_id, username)` from cache or GOG's `userData.json` endpoint.
    pub fn get_user_info(access_token: &str, fallback_user_id: &str) -> anyhow::Result<(String, String)> {
        let cache_path = Self::get_user_cache_path();
        if let Ok(content) = std::fs::read_to_string(&cache_path) {
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) {
                let uid = json.get("user_id").and_then(|v| v.as_str()).unwrap_or("");
                let uname = json.get("username").and_then(|v| v.as_str()).unwrap_or("");
                let matches_fallback = fallback_user_id.is_empty() || uid == fallback_user_id;
                if !uid.is_empty() && !uname.is_empty() && matches_fallback {
                    return Ok((uid.to_string(), uname.to_string()));
                }
            }
        }

        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()?;
        let resp = client
            .get("https://embed.gog.com/userData.json")
            .bearer_auth(access_token)
            .send()?;

        if !resp.status().is_success() {
            return Err(anyhow::anyhow!(
                "Failed to fetch GOG userData.json: HTTP {}",
                resp.status()
            ));
        }

        let data: serde_json::Value = resp.json()?;
        let uid = data
            .get("galaxyUserId")
            .or_else(|| data.get("userId"))
            .and_then(|v| v.as_str().map(String::from).or_else(|| v.as_u64().map(|n| n.to_string())))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback_user_id.to_string());
        let uname = data
            .get("username")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("GOGUser")
            .to_string();

        if let Some(parent) = cache_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(
            &cache_path,
            serde_json::json!({ "user_id": uid, "username": uname }).to_string(),
        );

        Ok((uid, uname))
    }

    /// Ensures the Wine prefix has the dummy `GalaxyCommunication.exe` file,
    /// `GalaxyCommunication` Windows service entry, and `GalaxyClient\paths` registry keys.
    pub fn ensure_prefix_setup(prefix: &str, proton_runner: Option<&str>) -> anyhow::Result<()> {
        let expanded_prefix = crate::core::paths::expand_home(prefix);
        let redists_dir = expanded_prefix.join("drive_c/ProgramData/GOG.com/Galaxy/redists");
        let client_dir = expanded_prefix.join("drive_c/ProgramData/GOG.com/Galaxy/client");
        std::fs::create_dir_all(&redists_dir)?;
        std::fs::create_dir_all(&client_dir)?;

        let dummy_exe = redists_dir.join("GalaxyCommunication.exe");
        if !dummy_exe.exists() {
            // Minimal MZ stub so Windows service/path existence checks succeed.
            std::fs::write(&dummy_exe, b"MZ\x90\x00")?;
        }

        let is_registered = [
            expanded_prefix.join("system.reg"),
            expanded_prefix.join("pfx/system.reg"),
        ]
        .iter()
        .any(|reg_path| {
            reg_path.exists()
                && std::fs::read_to_string(reg_path)
                    .map(|t| t.contains("GalaxyCommunication") && t.contains("GalaxyClient"))
                    .unwrap_or(false)
        });
        if is_registered {
            return Ok(());
        }

        let umu = which::which("umu-run")
            .ok()
            .or_else(|| {
                let p = PathBuf::from("/usr/bin/umu-run");
                p.exists().then_some(p)
            });

        let Some(umu_bin) = umu else {
            log::warn!("[Comet] umu-run not found; skipping GalaxyCommunication registry setup.");
            return Ok(());
        };

        let reg_file = expanded_prefix.join("theophany_galaxy_comet.reg");
        let reg_contents = concat!(
            "Windows Registry Editor Version 5.00\r\n\r\n",
            "[HKEY_LOCAL_MACHINE\\SOFTWARE\\WOW6432Node\\GOG.com\\GalaxyClient\\paths]\r\n",
            "\"client\"=\"C:\\\\ProgramData\\\\GOG.com\\\\Galaxy\\\\client\"\r\n",
            "\"redists\"=\"C:\\\\ProgramData\\\\GOG.com\\\\Galaxy\\\\redists\"\r\n\r\n",
            "[HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Services\\GalaxyCommunication]\r\n",
            "\"DisplayName\"=\"GalaxyCommunication\"\r\n",
            "\"ImagePath\"=\"C:\\\\ProgramData\\\\GOG.com\\\\Galaxy\\\\redists\\\\GalaxyCommunication.exe\"\r\n",
            "\"Start\"=dword:00000003\r\n",
            "\"Type\"=dword:00000010\r\n",
        );
        std::fs::write(&reg_file, reg_contents)?;

        let mut cmd = if Path::new("/.flatpak-info").exists() {
            let mut c = Command::new("flatpak-spawn");
            c.arg("--host").arg(&umu_bin);
            c
        } else {
            Command::new(&umu_bin)
        };
        cmd.env("WINEPREFIX", &expanded_prefix)
            .env("GAMEID", "umu-0");
        if let Some(runner) = proton_runner.filter(|r| !r.trim().is_empty()) {
            cmd.env("PROTONPATH", runner);
        }
        let output = cmd
            .arg("reg.exe")
            .arg("import")
            .arg(&reg_file)
            .output();

        let _ = std::fs::remove_file(&reg_file);

        match output {
            Ok(out) if out.status.success() => {
                log::info!("[Comet] Configured GalaxyCommunication service in {:?}", expanded_prefix);
            }
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr);
                log::warn!("[Comet] reg.exe import exited with {}: {}", out.status, err.trim());
            }
            Err(e) => {
                log::warn!("[Comet] Failed to run umu-run reg.exe import: {}", e);
            }
        }

        Ok(())
    }

    /// Spawns `comet` in the background with Theophany's GOG credentials.
    pub fn spawn() -> anyhow::Result<Child> {
        let binary = Self::find_binary()
            .ok_or_else(|| anyhow::anyhow!("comet binary not found"))?;
        let (access_token, refresh_token, fallback_uid) = GogDownloader::get_comet_credentials()?;
        let (user_id, username) = Self::get_user_info(&access_token, &fallback_uid)?;

        let mut cmd = Command::new(&binary);
        cmd.env("COMET_IDLE_WAIT", "10")
            .arg("--access-token")
            .arg(&access_token)
            .arg("--refresh-token")
            .arg(&refresh_token)
            .arg("--user-id")
            .arg(&user_id)
            .arg("--username")
            .arg(&username)
            .arg("-q")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = cmd.spawn()
            .map_err(|e| anyhow::anyhow!("Failed to spawn comet: {}", e))?;

        if let Some(stdout) = child.stdout.take() {
            std::thread::spawn(move || {
                use std::io::{BufRead, BufReader};
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    log::info!("[Comet] {}", line);
                }
            });
        }
        if let Some(stderr) = child.stderr.take() {
            std::thread::spawn(move || {
                use std::io::{BufRead, BufReader};
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    log::info!("[Comet] {}", line);
                }
            });
        }

        Ok(child)
    }

    /// Reports online / currently playing status to GOG's presence API.
    pub fn set_presence(game_id: &str, game_title: Option<&str>) -> anyhow::Result<()> {
        let (access_token, _, fallback_uid) = GogDownloader::get_comet_credentials()?;
        let (user_id, _) = Self::get_user_info(&access_token, &fallback_uid)?;
        let url = format!("https://presence.gog.com/users/{}/status", user_id);

        let mut body = serde_json::Map::new();
        body.insert("application_type".to_string(), serde_json::json!("Galaxy"));
        body.insert("force_status".to_string(), serde_json::json!("online"));
        body.insert("presence".to_string(), serde_json::json!("online"));
        body.insert("version".to_string(), serde_json::json!("2.0.70.11"));
        body.insert("game_id".to_string(), serde_json::json!(game_id));
        if let Some(title) = game_title.filter(|t| !t.trim().is_empty()) {
            body.insert("game_title".to_string(), serde_json::json!(title));
        }

        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()?;
        let resp = client
            .post(&url)
            .bearer_auth(&access_token)
            .json(&serde_json::Value::Object(body))
            .send()?;

        if !resp.status().is_success() {
            return Err(anyhow::anyhow!("GOG presence POST failed: HTTP {}", resp.status()));
        }
        log::info!("[Comet] Set GOG presence online (playing {})", game_id);
        Ok(())
    }

    /// Clears online / playing presence on GOG when the game exits.
    pub fn clear_presence() -> anyhow::Result<()> {
        let (access_token, _, fallback_uid) = GogDownloader::get_comet_credentials()?;
        let (user_id, _) = Self::get_user_info(&access_token, &fallback_uid)?;
        let url = format!("https://presence.gog.com/users/{}/status", user_id);

        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()?;
        let resp = client.delete(&url).bearer_auth(&access_token).send()?;
        if !resp.status().is_success() {
            return Err(anyhow::anyhow!("GOG presence DELETE failed: HTTP {}", resp.status()));
        }
        log::info!("[Comet] Cleared GOG online presence");
        Ok(())
    }

    /// Posts session playtime (in minutes) to GOG's gameplay sessions API.
    pub fn sync_playtime(
        game_id: &str,
        start_epoch_secs: u64,
        duration_secs: i64,
    ) -> anyhow::Result<()> {
        if duration_secs < 30 {
            return Ok(());
        }
        let minutes = ((duration_secs + 30) / 60).max(1);
        let (access_token, _, fallback_uid) = GogDownloader::get_comet_credentials()?;
        let (user_id, _) = Self::get_user_info(&access_token, &fallback_uid)?;
        let url = format!(
            "https://gameplay.gog.com/games/{}/users/{}/sessions",
            game_id, user_id
        );

        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()?;
        let resp = client
            .post(&url)
            .bearer_auth(&access_token)
            .json(&serde_json::json!({
                "session_date": start_epoch_secs,
                "time": minutes
            }))
            .send()?;

        if !resp.status().is_success() {
            return Err(anyhow::anyhow!("GOG playtime POST failed: HTTP {}", resp.status()));
        }
        log::info!("[Comet] Synced {} min playtime to GOG for {}", minutes, game_id);
        Ok(())
    }

    /// Fetches total playtime (in seconds) recorded on GOG's servers for `game_id`.
    pub fn get_server_playtime_secs(game_id: &str) -> anyhow::Result<i64> {
        let (access_token, _, fallback_uid) = GogDownloader::get_comet_credentials()?;
        let (user_id, _) = Self::get_user_info(&access_token, &fallback_uid)?;
        let url = format!(
            "https://gameplay.gog.com/games/{}/users/{}/sessions",
            game_id, user_id
        );

        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()?;
        let resp = client.get(&url).bearer_auth(&access_token).send()?;
        if !resp.status().is_success() {
            return Err(anyhow::anyhow!("GOG playtime GET failed: HTTP {}", resp.status()));
        }

        let json: serde_json::Value = resp.json()?;
        let mins = json.get("time_sum").and_then(|v| v.as_i64()).unwrap_or(0);
        Ok(mins * 60)
    }

    /// Resolves a GOG game's `clientId` from local `goggame-<id>.info`, cache, or GOG's build metadata.
    pub fn resolve_client_id(game_id: &str, game_dir: Option<&str>) -> Option<String> {
        if let Some(cid) = GogDownloader::read_client_id_from_dir(game_id, game_dir) {
            return Some(cid);
        }

        let cache_path = crate::core::paths::get_config_dir().join("gog_client_ids.json");
        let mut cache: std::collections::HashMap<String, String> = std::fs::read_to_string(&cache_path)
            .ok()
            .and_then(|c| serde_json::from_str(&c).ok())
            .unwrap_or_default();
        if let Some(cid) = cache.get(game_id) {
            if !cid.is_empty() {
                return Some(cid.clone());
            }
        }

        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .ok()?;

        for os in ["windows", "linux"] {
            let builds_url = format!(
                "https://content-system.gog.com/products/{}/os/{}/builds?generation=2",
                game_id, os
            );
            let Ok(resp) = client.get(&builds_url).send() else { continue };
            if !resp.status().is_success() { continue; }
            let Ok(builds) = resp.json::<serde_json::Value>() else { continue };
            let Some(meta_url) = builds
                .get("items")
                .and_then(|i| i.as_array())
                .and_then(|a| a.first())
                .and_then(|b| b.get("link"))
                .and_then(|l| l.as_str()) else { continue };

            let Ok(meta_resp) = client.get(meta_url).send() else { continue };
            if !meta_resp.status().is_success() { continue; }
            let Ok(bytes) = meta_resp.bytes() else { continue };

            let mut decoder = flate2::read::ZlibDecoder::new(&bytes[..]);
            let mut decoded = String::new();
            if std::io::Read::read_to_string(&mut decoder, &mut decoded).is_err() {
                continue;
            }
            if let Ok(meta) = serde_json::from_str::<serde_json::Value>(&decoded) {
                if let Some(cid) = meta.get("clientId").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                    cache.insert(game_id.to_string(), cid.to_string());
                    if let Ok(json) = serde_json::to_string_pretty(&cache) {
                        let _ = std::fs::write(&cache_path, json);
                    }
                    return Some(cid.to_string());
                }
            }
        }
        None
    }

    /// Fetches GOG achievements for `game_id` (works for both installed and uninstalled games).
    pub fn fetch_achievements(game_id: &str, game_dir: Option<&str>) -> anyhow::Result<String> {
        let client_id = Self::resolve_client_id(game_id, game_dir)
            .ok_or_else(|| anyhow::anyhow!("Could not resolve GOG clientId for {} (game may not have Galaxy achievements)", game_id))?;

        let (access_token, _, fallback_uid) = GogDownloader::get_comet_credentials()?;
        let (user_id, _) = Self::get_user_info(&access_token, &fallback_uid)?;
        let url = format!(
            "https://gameplay.gog.com/clients/{}/users/{}/achievements",
            client_id, user_id
        );

        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()?;
        let resp = client.get(&url).bearer_auth(&access_token).send()?;
        if !resp.status().is_success() {
            return Err(anyhow::anyhow!("GOG achievements GET failed: HTTP {}", resp.status()));
        }

        let raw: serde_json::Value = resp.json()?;
        let items = raw
            .get("items")
            .and_then(|i| i.as_array())
            .cloned()
            .unwrap_or_default();

        let mut total_count = 0usize;
        let mut unlocked_count = 0usize;
        let mut achievements = Vec::with_capacity(items.len());

        for item in items {
            let date_unlocked = item
                .get("date_unlocked")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(String::from);
            let unlocked = date_unlocked.is_some();
            total_count += 1;
            if unlocked {
                unlocked_count += 1;
            }

            let key = item
                .get("achievement_key")
                .or_else(|| item.get("achievement_id"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let visible = item.get("visible").and_then(|v| v.as_bool()).unwrap_or(true);
            let name = item
                .get("name")
                .and_then(|v| v.as_str())
                .filter(|_| visible || unlocked)
                .unwrap_or("Hidden Achievement")
                .to_string();
            let desc = item
                .get("description")
                .and_then(|v| v.as_str())
                .filter(|_| visible || unlocked)
                .unwrap_or("")
                .to_string();
            let icon_unlocked = item
                .get("image_url_unlocked")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let icon_locked = item
                .get("image_url_locked")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            achievements.push(serde_json::json!({
                "name": key,
                "displayName": name,
                "description": desc,
                "icon": icon_unlocked,
                "icongray": icon_locked,
                "unlocked": unlocked,
                "date_unlocked": date_unlocked.unwrap_or_default(),
            }));
        }

        Ok(serde_json::json!({
            "total_count": total_count,
            "unlocked_count": unlocked_count,
            "achievements": achievements,
        })
        .to_string())
    }
}
