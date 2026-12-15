#![allow(non_snake_case)]
use qmetaobject::prelude::*;
use std::sync::mpsc;
use std::cell::RefCell;

enum AsyncResponse {
    LegendaryDownloadStatus(bool, String),
    YtdlpDownloadStatus(bool, String),
    GogdlDownloadStatus(bool, String),
    CometDownloadStatus(bool, String),
    NileDownloadStatus(bool, String),
    EosOverlayStatus(bool, String),
    EosOverlayInfo(String),
}

#[derive(QObject, Default)]
#[allow(non_snake_case)]
pub struct AppInfo {
    base: qt_base_class!(trait QObject),
    getDataPath: qt_method!(fn(&self) -> QString),
    getConfigPath: qt_method!(fn(&self) -> QString),
    getAssetsDir: qt_method!(fn(&self) -> QString),
    getTrayIconPath: qt_method!(fn(&self) -> QString),
    checkYtdlp: qt_method!(fn(&self, custom_path: String) -> String),
    checkLegendary: qt_method!(fn(&self, custom_path: String) -> String),
    downloadLegendary: qt_method!(fn(&self)),
    checkGogdl: qt_method!(fn(&self, custom_path: String) -> String),
    downloadGogdl: qt_method!(fn(&self)),
    checkComet: qt_method!(fn(&self) -> String),
    downloadComet: qt_method!(fn(&self)),
    checkNile: qt_method!(fn(&self, custom_path: String) -> String),
    downloadNile: qt_method!(fn(&self)),
    checkAsyncResponses: qt_method!(fn(&mut self)),
    getVersion: qt_method!(fn(&self) -> QString),
    checkForUpdates: qt_method!(fn(&self)),
    triggerEosOverlayCheck: qt_method!(fn(&self)),
    getEosOverlayInfo: qt_method!(fn(&self) -> String),
    installEosOverlay: qt_method!(fn(&self)),
    updateEosOverlay: qt_method!(fn(&self)),
    removeEosOverlay: qt_method!(fn(&self) -> bool),
    downloadYtdlp: qt_method!(fn(&self)),
    updateAvailable: qt_signal!(version: String, notes: String, url: String),
    legendaryDownloadStatus: qt_signal!(success: bool, message: String),
    ytdlpDownloadStatus: qt_signal!(success: bool, message: String),
    gogdlDownloadStatus: qt_signal!(success: bool, message: String),
    cometDownloadStatus: qt_signal!(success: bool, message: String),
    nileDownloadStatus: qt_signal!(success: bool, message: String),
    eosOverlayStatus: qt_signal!(success: bool, message: String),
    eosOverlayInfoReceived: qt_signal!(info: String),

    // Internals
    tx: RefCell<Option<mpsc::Sender<AsyncResponse>>>,
    rx: RefCell<Option<mpsc::Receiver<AsyncResponse>>>,
}

#[allow(non_snake_case)]
impl AppInfo {
    fn ensure_channels(&self) {
        if self.tx.borrow().is_none() {
            let (tx, rx) = mpsc::channel();
            *self.tx.borrow_mut() = Some(tx);
            *self.rx.borrow_mut() = Some(rx);
        }
    }

    fn getDataPath(&self) -> QString {
        crate::core::paths::get_data_dir().to_string_lossy().to_string().into()
    }

    fn getConfigPath(&self) -> QString {
        crate::core::paths::get_config_dir().to_string_lossy().to_string().into()
    }

    fn getAssetsDir(&self) -> QString {
        crate::core::paths::get_assets_dir().to_string_lossy().to_string().into()
    }

    fn getTrayIconPath(&self) -> QString {
        let path = crate::core::paths::get_assets_dir().join("tray_icon.png");
        format!("file://{}", path.to_string_lossy()).into()
    }

    fn getVersion(&self) -> QString {
        env!("CARGO_PKG_VERSION").into()
    }

    fn checkLegendary(&self, custom_path: String) -> String {
        let binary = if custom_path.is_empty() {
            // Check tools dir first
            let internal = crate::core::paths::get_tools_dir().join("legendary");
            if internal.exists() {
                internal.to_string_lossy().to_string()
            } else {
                "legendary".to_string()
            }
        } else {
            custom_path
        };

        match std::process::Command::new(&binary).arg("--version").output() {
            Ok(output) => {
                if output.status.success() {
                    let version = String::from_utf8_lossy(&output.stdout).trim().to_string();
                    serde_json::json!({
                        "found": true,
                        "path": binary,
                        "version": version
                    }).to_string()
                } else {
                    serde_json::json!({ "found": false }).to_string()
                }
            }
            Err(_) => {
                serde_json::json!({ "found": false }).to_string()
            }
        }
    }

    fn checkGogdl(&self, custom_path: String) -> String {
        let resolved = if !custom_path.trim().is_empty() {
            let p = std::path::PathBuf::from(custom_path.trim());
            if p.exists() { Some(p) } else { None }
        } else {
            crate::core::gog::GogDownloader::find_binary()
        };
        Self::check_tool_version("gogdl", resolved)
    }

    fn checkComet(&self) -> String {
        Self::check_tool_version("comet", crate::core::comet::CometWrapper::find_binary())
    }

    fn checkNile(&self, custom_path: String) -> String {
        let resolved = if !custom_path.trim().is_empty() {
            let p = std::path::PathBuf::from(custom_path.trim());
            if p.exists() { Some(p) } else { None }
        } else {
            crate::core::nile::NileWrapper::find_binary()
        };
        Self::check_tool_version("nile", resolved)
    }

    fn check_tool_version(name: &str, resolved: Option<std::path::PathBuf>) -> String {
        let Some(binary) = resolved else {
            return serde_json::json!({ "found": false }).to_string();
        };
        match std::process::Command::new(&binary).arg("--version").output() {
            Ok(output) if output.status.success() => {
                let version = String::from_utf8_lossy(&output.stdout).trim().to_string();
                serde_json::json!({
                    "found": true,
                    "path": binary.to_string_lossy(),
                    "version": if version.is_empty() { name.to_string() } else { version }
                }).to_string()
            }
            _ => serde_json::json!({ "found": false }).to_string(),
        }
    }

    fn downloadGogdl(&self) {
        self.ensure_channels();
        let Some(tx) = self.tx.borrow().as_ref().cloned() else { return };
        std::thread::spawn(move || {
            let res = Self::download_github_release_binary(
                "Heroic-Games-Launcher/heroic-gogdl",
                "gogdl",
                |name| {
                    let lower = name.to_lowercase();
                    lower.contains("gogdl")
                        && lower.contains("linux")
                        && (lower.contains("x86_64") || lower.contains("x64") || !lower.contains("arm"))
                        && !lower.ends_with(".sha256")
                },
            );
            match res {
                Ok(msg) => { let _ = tx.send(AsyncResponse::GogdlDownloadStatus(true, msg)); }
                Err(e) => { let _ = tx.send(AsyncResponse::GogdlDownloadStatus(false, e)); }
            }
        });
    }

    fn downloadComet(&self) {
        self.ensure_channels();
        let Some(tx) = self.tx.borrow().as_ref().cloned() else { return };
        std::thread::spawn(move || {
            let res = Self::download_github_release_binary(
                "imLinguin/comet",
                "comet",
                |name| {
                    let lower = name.to_lowercase();
                    lower.contains("x86_64")
                        && lower.contains("linux")
                        && !lower.ends_with(".sha256")
                        && !lower.ends_with(".sig")
                },
            );
            match res {
                Ok(msg) => { let _ = tx.send(AsyncResponse::CometDownloadStatus(true, msg)); }
                Err(e) => { let _ = tx.send(AsyncResponse::CometDownloadStatus(false, e)); }
            }
        });
    }

    fn downloadNile(&self) {
        self.ensure_channels();
        let Some(tx) = self.tx.borrow().as_ref().cloned() else { return };
        std::thread::spawn(move || {
            let res = Self::download_github_release_binary(
                "imLinguin/nile",
                "nile",
                |name| {
                    let lower = name.to_lowercase();
                    lower == "nile_linux_x86_64"
                        || (lower.contains("linux")
                            && (lower.contains("x86_64") || lower.contains("x64"))
                            && !lower.ends_with(".sha256")
                            && !lower.ends_with(".sig"))
                },
            );
            match res {
                Ok(msg) => { let _ = tx.send(AsyncResponse::NileDownloadStatus(true, msg)); }
                Err(e) => { let _ = tx.send(AsyncResponse::NileDownloadStatus(false, e)); }
            }
        });
    }

    fn download_github_release_binary(
        repo: &str,
        dest_name: &str,
        asset_match: fn(&str) -> bool,
    ) -> Result<String, String> {
        let client = reqwest::blocking::Client::builder()
            .user_agent("Theophany")
            .build()
            .map_err(|e| format!("HTTP client error: {}", e))?;

        let api_url = format!("https://api.github.com/repos/{}/releases/latest", repo);
        let release_json: serde_json::Value = client
            .get(&api_url)
            .send()
            .map_err(|e| format!("Failed to query GitHub release: {}", e))?
            .error_for_status()
            .map_err(|e| format!("GitHub API error: {}", e))?
            .json()
            .map_err(|e| format!("Invalid GitHub JSON: {}", e))?;

        let assets = release_json
            .get("assets")
            .and_then(|a| a.as_array())
            .ok_or_else(|| "No release assets found".to_string())?;

        let asset = assets
            .iter()
            .find(|a| a.get("name").and_then(|n| n.as_str()).is_some_and(asset_match))
            .ok_or_else(|| format!("No matching Linux x86_64 asset found in {}", repo))?;

        let dl_url = asset
            .get("browser_download_url")
            .and_then(|u| u.as_str())
            .ok_or_else(|| "Asset missing download URL".to_string())?;

        let tools_dir = crate::core::paths::get_tools_dir();
        std::fs::create_dir_all(&tools_dir)
            .map_err(|e| format!("Failed to create tools directory: {}", e))?;
        let dest_path = tools_dir.join(dest_name);

        let mut resp = client
            .get(dl_url)
            .send()
            .map_err(|e| format!("Download request failed: {}", e))?
            .error_for_status()
            .map_err(|e| format!("Server returned error: {}", e))?;

        let mut file = std::fs::File::create(&dest_path)
            .map_err(|e| format!("Failed to create file: {}", e))?;
        std::io::copy(&mut resp, &mut file)
            .map_err(|e| format!("Download failed: {}", e))?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(metadata) = std::fs::metadata(&dest_path) {
                let mut perms = metadata.permissions();
                perms.set_mode(perms.mode() | 0o111);
                let _ = std::fs::set_permissions(&dest_path, perms);
            }
        }

        Ok("Download complete".to_string())
    }

    fn downloadLegendary(&self) {
        self.ensure_channels();
        let tx = match self.tx.borrow().as_ref() {
            Some(t) => t.clone(),
            None => return,
        };

        std::thread::spawn(move || {
            let tools_dir = crate::core::paths::get_tools_dir();
            let dest_path = tools_dir.join("legendary");
            let url = "https://github.com/legendary-gl/legendary/releases/latest/download/legendary_linux_x64";

            log::debug!("[AppInfo] Downloading Legendary from: {}", url);
            
            let client = reqwest::blocking::Client::builder()
                .user_agent("Theophany")
                .build()
                .unwrap_or_default();

            match client.get(url).send() {
                Ok(mut response) => {
                    if response.status().is_success() {
                        if let Err(e) = std::fs::create_dir_all(&tools_dir) {
                            let _ = tx.send(AsyncResponse::LegendaryDownloadStatus(false, format!("Failed to create tools directory: {}", e)));
                            return;
                        }

                        let mut file = match std::fs::File::create(&dest_path) {
                            Ok(f) => f,
                            Err(e) => {
                                let _ = tx.send(AsyncResponse::LegendaryDownloadStatus(false, format!("Failed to create file: {}", e)));
                                return;
                            }
                        };

                        if let Err(e) = std::io::copy(&mut response, &mut file) {
                            let _ = tx.send(AsyncResponse::LegendaryDownloadStatus(false, format!("Download failed: {}", e)));
                            return;
                        }

                        // Set executable permissions
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::PermissionsExt;
                            if let Ok(metadata) = std::fs::metadata(&dest_path) {
                                let mut perms = metadata.permissions();
                                perms.set_mode(perms.mode() | 0o111);
                                let _ = std::fs::set_permissions(&dest_path, perms);
                            }
                        }

                        log::debug!("[AppInfo] Legendary downloaded successfully to {:?}", dest_path);
                        let _ = tx.send(AsyncResponse::LegendaryDownloadStatus(true, "Download complete".to_string()));
                    } else {
                        let _ = tx.send(AsyncResponse::LegendaryDownloadStatus(false, format!("Server returned error: {}", response.status())));
                    }
                }
                Err(e) => {
                    let _ = tx.send(AsyncResponse::LegendaryDownloadStatus(false, format!("Request failed: {}", e)));
                }
            }
        });
    }

    fn downloadYtdlp(&self) {
        self.ensure_channels();
        let tx = match self.tx.borrow().as_ref() {
            Some(t) => t.clone(),
            None => return,
        };

        std::thread::spawn(move || {
            let tools_dir = crate::core::paths::get_tools_dir();
            if let Err(e) = std::fs::create_dir_all(&tools_dir) {
                let _ = tx.send(AsyncResponse::YtdlpDownloadStatus(false, format!("Failed to create tools directory: {}", e)));
                return;
            }

            let client = reqwest::blocking::Client::builder()
                .user_agent("Theophany")
                .build()
                .unwrap_or_default();

            // 1. Download yt-dlp
            let ytdlp_url = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp";
            let ytdlp_path = tools_dir.join("yt-dlp");
            log::debug!("[AppInfo] Downloading yt-dlp from: {}", ytdlp_url);
            let _ = tx.send(AsyncResponse::YtdlpDownloadStatus(false, "Downloading yt-dlp...".to_string()));

            match client.get(ytdlp_url).send() {
                Ok(response) => {
                    let mut response: reqwest::blocking::Response = response;
                    if response.status().is_success() {
                        let mut file = match std::fs::File::create(&ytdlp_path) {
                            Ok(f) => f,
                            Err(e) => {
                                let _ = tx.send(AsyncResponse::YtdlpDownloadStatus(false, format!("Failed to create yt-dlp file: {}", e)));
                                return;
                            }
                        };
                        if let Err(e) = std::io::copy(&mut response, &mut file) {
                            let _ = tx.send(AsyncResponse::YtdlpDownloadStatus(false, format!("yt-dlp download failed: {}", e)));
                            return;
                        }
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::PermissionsExt;
                            if let Ok(metadata) = std::fs::metadata(&ytdlp_path) {
                                let mut perms = metadata.permissions();
                                perms.set_mode(perms.mode() | 0o111);
                                let _ = std::fs::set_permissions(&ytdlp_path, perms);
                            }
                        }
                    } else {
                        let _ = tx.send(AsyncResponse::YtdlpDownloadStatus(false, format!("yt-dlp check failed: {}", response.status())));
                        return;
                    }
                }
                Err(e) => {
                    let _ = tx.send(AsyncResponse::YtdlpDownloadStatus(false, format!("yt-dlp connection failed: {}", e)));
                    return;
                }
            }

            // 2. Download ejs (JavaScript helper)
            // Note: We use yt.solver.lib.js and save it as yt-dlp-ejs.js
            let ejs_url = "https://github.com/yt-dlp/ejs/releases/latest/download/yt.solver.lib.js";
            let ejs_path = tools_dir.join("yt-dlp-ejs.js");
            log::debug!("[AppInfo] Downloading ejs component from: {}", ejs_url);
            let _ = tx.send(AsyncResponse::YtdlpDownloadStatus(false, "Downloading ejs helper...".to_string()));

            match client.get(ejs_url).send() {
                Ok(response) => {
                    let mut response: reqwest::blocking::Response = response;
                    if response.status().is_success() {
                        let mut file = match std::fs::File::create(&ejs_path) {
                            Ok(f) => f,
                            Err(e) => {
                                let _ = tx.send(AsyncResponse::YtdlpDownloadStatus(false, format!("Failed to create ejs file: {}", e)));
                                return;
                            }
                        };
                        if let Err(e) = std::io::copy(&mut response, &mut file) {
                            let _ = tx.send(AsyncResponse::YtdlpDownloadStatus(false, format!("ejs download failed: {}", e)));
                            return;
                        }
                        let _ = tx.send(AsyncResponse::YtdlpDownloadStatus(true, "Tools installed successfully".to_string()));
                    } else {
                        let _ = tx.send(AsyncResponse::YtdlpDownloadStatus(false, format!("ejs check failed: {}", response.status())));
                    }
                }
                Err(e) => {
                    let _ = tx.send(AsyncResponse::YtdlpDownloadStatus(false, format!("ejs connection failed: {}", e)));
                }
            }
        });
    }

    fn checkAsyncResponses(&mut self) {
        self.ensure_channels();
        let mut messages = Vec::new();
        {
            let mut rx_borrow = self.rx.borrow_mut();
            if let Some(rx) = rx_borrow.as_mut() {
                while let Ok(msg) = rx.try_recv() {
                    messages.push(msg);
                }
            }
        }

        for msg in messages {
            match msg {
                AsyncResponse::LegendaryDownloadStatus(success, message) => {
                    self.legendaryDownloadStatus(success, message);
                }
                AsyncResponse::YtdlpDownloadStatus(success, message) => {
                    self.ytdlpDownloadStatus(success, message);
                }
                AsyncResponse::GogdlDownloadStatus(success, message) => {
                    self.gogdlDownloadStatus(success, message);
                }
                AsyncResponse::CometDownloadStatus(success, message) => {
                    self.cometDownloadStatus(success, message);
                }
                AsyncResponse::NileDownloadStatus(success, message) => {
                    self.nileDownloadStatus(success, message);
                }
                AsyncResponse::EosOverlayStatus(success, message) => {
                    self.eosOverlayStatus(success, message);
                }
                AsyncResponse::EosOverlayInfo(info) => {
                    self.eosOverlayInfoReceived(info.into());
                }
            }
        }
    }

    fn checkYtdlp(&self, custom_path: String) -> String {
        let binary = if !custom_path.is_empty() {
            custom_path
        } else {
            let internal = crate::core::paths::get_tools_dir().join("yt-dlp");
            if internal.exists() {
                internal.to_string_lossy().to_string()
            } else {
                "yt-dlp".to_string()
            }
        };

        match std::process::Command::new(&binary).arg("--version").output() {
            Ok(output) => {
                if output.status.success() {
                    let version = String::from_utf8_lossy(&output.stdout).trim().to_string();
                    serde_json::json!({
                        "found": true,
                        "path": binary,
                        "version": version
                    }).to_string()
                } else {
                    serde_json::json!({ "found": false }).to_string()
                }
            }
            Err(_) => {
                serde_json::json!({ "found": false }).to_string()
            }
        }
    }


    fn getEosOverlayInfo(&self) -> String {
        match crate::core::legendary::LegendaryWrapper::eos_overlay_info() {
            Ok(info) => info,
            Err(e) => format!("Error: {}", e),
        }
    }

    fn triggerEosOverlayCheck(&self) {
        self.ensure_channels();
        let tx = match self.tx.borrow().as_ref() {
            Some(t) => t.clone(),
            None => return,
        };

        std::thread::spawn(move || {
            let info = match crate::core::legendary::LegendaryWrapper::eos_overlay_info() {
                Ok(i) => i,
                Err(e) => format!("Error: {}", e),
            };
            let _ = tx.send(AsyncResponse::EosOverlayInfo(info));
        });
    }

    fn installEosOverlay(&self) {
        self.ensure_channels();
        let tx = match self.tx.borrow().as_ref() {
            Some(t) => t.clone(),
            None => return,
        };

        std::thread::spawn(move || {
            let path = crate::core::paths::get_tools_dir().join("eos-overlay");
            match crate::core::legendary::LegendaryWrapper::eos_overlay_install(Some(path)) {
                Ok(mut child) => {
                    use std::io::{BufRead, BufReader};
                    
                    // Drain stdout and stderr in background threads to avoid deadlocks
                    let stdout = child.stdout.take();
                    let stderr = child.stderr.take();
                    
                    if let Some(out) = stdout {
                        std::thread::spawn(move || {
                            let reader = BufReader::new(out);
                            for line in reader.lines().flatten() {
                                log::info!("[EosOverlay] {}", line);
                            }
                        });
                    }
                    if let Some(err) = stderr {
                        std::thread::spawn(move || {
                            let reader = BufReader::new(err);
                            for line in reader.lines().flatten() {
                                log::error!("[EosOverlay] {}", line);
                            }
                        });
                    }

                    let status = child.wait();
                    let success = status.map(|s| s.success()).unwrap_or(false);
                    let msg = if success { "Installation complete".to_string() } else { "Installation failed".to_string() };
                    let _ = tx.send(AsyncResponse::EosOverlayStatus(success, msg));
                }
                Err(e) => {
                    let _ = tx.send(AsyncResponse::EosOverlayStatus(false, format!("Failed to start installation: {}", e)));
                }
            }
        });
    }

    fn updateEosOverlay(&self) {
        self.ensure_channels();
        let tx = match self.tx.borrow().as_ref() {
            Some(t) => t.clone(),
            None => return,
        };

        std::thread::spawn(move || {
            let path = crate::core::paths::get_tools_dir().join("eos-overlay");
            match crate::core::legendary::LegendaryWrapper::eos_overlay_update(Some(path)) {
                Ok(mut child) => {
                    use std::io::{BufRead, BufReader};
                    
                    let stdout = child.stdout.take();
                    let stderr = child.stderr.take();
                    
                    if let Some(out) = stdout {
                        std::thread::spawn(move || {
                            let reader = BufReader::new(out);
                            for line in reader.lines().flatten() {
                                log::info!("[EosOverlay] {}", line);
                            }
                        });
                    }
                    if let Some(err) = stderr {
                        std::thread::spawn(move || {
                            let reader = BufReader::new(err);
                            for line in reader.lines().flatten() {
                                log::error!("[EosOverlay] {}", line);
                            }
                        });
                    }

                    let status = child.wait();
                    let success = status.map(|s| s.success()).unwrap_or(false);
                    let msg = if success { "Update complete".to_string() } else { "Update failed".to_string() };
                    let _ = tx.send(AsyncResponse::EosOverlayStatus(success, msg));
                }
                Err(e) => {
                    let _ = tx.send(AsyncResponse::EosOverlayStatus(false, format!("Failed to start update: {}", e)));
                }
            }
        });
    }

    fn removeEosOverlay(&self) -> bool {
        crate::core::legendary::LegendaryWrapper::eos_overlay_remove().is_ok()
    }

    fn checkForUpdates(&self) {
        let current_version = env!("CARGO_PKG_VERSION");
        let client = reqwest::blocking::Client::builder()
            .user_agent("Theophany")
            .build()
            .unwrap_or_default();

        let latest_url = "https://api.github.com/repos/oldlamps/theophany/releases/latest";
        
        log::debug!("[AppInfo] Checking for updates at: {}", latest_url);
        log::debug!("[AppInfo] Current version: {}", current_version);

        match client.get(latest_url).send() {
            Ok(response) => {
                log::debug!("[AppInfo] GitHub Response Status: {}", response.status());
                if let Ok(json) = response.json::<serde_json::Value>() {
                    if let Some(tag_name) = json["tag_name"].as_str() {
                        let latest_version = tag_name.trim_start_matches('v');
                        log::debug!("[AppInfo] Latest release version found: {}", latest_version);
                        
                        if is_version_greater(latest_version, current_version) {
                            log::info!("[AppInfo] New update available! {} > {}", latest_version, current_version);
                            let notes = json["body"].as_str().unwrap_or("").to_string();
                            let url = json["html_url"].as_str().unwrap_or("").to_string();
                            self.updateAvailable(latest_version.to_string(), notes, url);
                        } else {
                            log::debug!("[AppInfo] App is up to date ({} <= {})", latest_version, current_version);
                        }
                    } else {
                        log::warn!("[AppInfo] No tag_name found in GitHub response");
                    }
                } else {
                    log::error!("[AppInfo] Failed to parse GitHub JSON response");
                }
            }
            Err(e) => {
                log::error!("[AppInfo] Failed to check for updates: {}", e);
            }
        }
    }
}

fn is_version_greater(latest: &str, current: &str) -> bool {
    fn sanitize(v: &str) -> &str {
        v.trim_start_matches('v').split('-').next().unwrap_or("0")
    }
    
    let latest_clean = sanitize(latest);
    let current_clean = sanitize(current);

    let latest_parts: Vec<&str> = latest_clean.split('.').collect();
    let current_parts: Vec<&str> = current_clean.split('.').collect();

    for i in 0..std::cmp::max(latest_parts.len(), current_parts.len()) {
        let latest_part = latest_parts.get(i).and_then(|&s| s.parse::<u32>().ok()).unwrap_or(0);
        let current_part = current_parts.get(i).and_then(|&s| s.parse::<u32>().ok()).unwrap_or(0);

        if latest_part > current_part {
            return true;
        } else if latest_part < current_part {
            return false;
        }
    }
    false
}
