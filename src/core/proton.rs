use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProtonSource {
    GeProton,
    ProtonCachyOs,
}

impl ProtonSource {
    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "ge-proton" | "ge_proton" | "geproton" | "ge-proton-latest" => Some(Self::GeProton),
            "proton-cachyos" | "proton_cachyos" | "protoncachyos" | "proton-cachyos-latest" => {
                Some(Self::ProtonCachyOs)
            }
            _ => None,
        }
    }

    pub fn as_id(&self) -> &'static str {
        match self {
            Self::GeProton => "ge-proton",
            Self::ProtonCachyOs => "proton-cachyos",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            Self::GeProton => "GE-Proton",
            Self::ProtonCachyOs => "Proton-CachyOS",
        }
    }

    pub fn latest_folder_name(&self) -> &'static str {
        match self {
            Self::GeProton => "GE-Proton-latest",
            Self::ProtonCachyOs => "Proton-CachyOS-latest",
        }
    }

    pub fn github_repo(&self) -> &'static str {
        match self {
            Self::GeProton => "GloriousEggroll/proton-ge-custom",
            Self::ProtonCachyOs => "CachyOS/proton-cachyos",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProtonReleaseInfo {
    pub source: String,
    pub tag_name: String,
    pub published_at: String,
    pub asset_name: String,
    pub download_url: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledProtonRunner {
    pub folder_name: String,
    pub path: String,
    pub version: String,
    pub source: String,
    pub is_latest_channel: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TheophanyProtonMeta {
    tag_name: String,
    source: String,
    asset_name: String,
    installed_at: String,
}

pub fn get_compatibility_tools_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".local/share/Steam/compatibilitytools.d")
}

fn read_installed_version(runner_dir: &Path, folder_name: &str) -> (String, String) {
    // 1. Check our own .theophany_version metadata file
    let meta_path = runner_dir.join(".theophany_version");
    if let Ok(content) = std::fs::read_to_string(&meta_path) {
        if let Ok(meta) = serde_json::from_str::<TheophanyProtonMeta>(&content) {
            return (meta.tag_name, meta.source);
        }
    }

    // 2. Fallback: Proton's standard `version` file (format: "<timestamp> <tag>")
    let version_file = runner_dir.join("version");
    if let Ok(content) = std::fs::read_to_string(&version_file) {
        let trimmed = content.trim();
        if !trimmed.is_empty() {
            let ver = trimmed
                .split_whitespace()
                .nth(1)
                .unwrap_or(trimmed)
                .to_string();
            let src = infer_source_from_name(folder_name, &ver);
            return (ver, src);
        }
    }

    // 3. Fallback: compatibilitytool.vdf display_name
    let vdf_file = runner_dir.join("compatibilitytool.vdf");
    if let Ok(content) = std::fs::read_to_string(&vdf_file) {
        for line in content.lines() {
            let lower = line.to_lowercase();
            if lower.contains("\"display_name\"") {
                let parts: Vec<&str> = line.split('"').collect();
                if parts.len() >= 4 {
                    let ver = parts[3].trim().to_string();
                    if !ver.is_empty() {
                        let src = infer_source_from_name(folder_name, &ver);
                        return (ver, src);
                    }
                }
            }
        }
    }

    let src = infer_source_from_name(folder_name, folder_name);
    (folder_name.to_string(), src)
}

fn infer_source_from_name(folder_name: &str, version: &str) -> String {
    let combined = format!("{} {}", folder_name, version).to_lowercase();
    if combined.contains("cachyos") {
        ProtonSource::ProtonCachyOs.as_id().to_string()
    } else if combined.contains("ge-proton") || combined.contains("proton-ge") {
        ProtonSource::GeProton.as_id().to_string()
    } else {
        "custom".to_string()
    }
}

pub fn list_installed_runners(dir: &Path) -> Vec<InstalledProtonRunner> {
    let mut runners = Vec::new();
    if !dir.exists() {
        return runners;
    }

    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let folder_name = entry.file_name().to_string_lossy().to_string();
            if folder_name.starts_with('.') || !path.is_dir() {
                continue;
            }
            let (version, source) = read_installed_version(&path, &folder_name);
            let is_latest_channel = folder_name == ProtonSource::GeProton.latest_folder_name()
                || folder_name == ProtonSource::ProtonCachyOs.latest_folder_name();

            runners.push(InstalledProtonRunner {
                folder_name,
                path: path.to_string_lossy().to_string(),
                version,
                source,
                is_latest_channel,
            });
        }
    }

    // Sort: -latest channels first, then alphabetical descending
    runners.sort_by(|a, b| {
        b.is_latest_channel
            .cmp(&a.is_latest_channel)
            .then_with(|| b.folder_name.cmp(&a.folder_name))
    });

    runners
}

fn select_asset_for_source(source: ProtonSource, assets: &[serde_json::Value]) -> Option<(String, String, u64)> {
    let find_matching = |predicate: &dyn Fn(&str) -> bool| -> Option<(String, String, u64)> {
        assets.iter().find_map(|a| {
            let name = a.get("name")?.as_str()?;
            if predicate(name) {
                let url = a.get("browser_download_url")?.as_str()?.to_string();
                let size = a.get("size").and_then(|s| s.as_u64()).unwrap_or(0);
                Some((name.to_string(), url, size))
            } else {
                None
            }
        })
    };

    match source {
        ProtonSource::GeProton => find_matching(&|name| {
            let lower = name.to_lowercase();
            (lower.ends_with(".tar.gz") || lower.ends_with(".tar.xz") || lower.ends_with(".tar.zst"))
                && !lower.contains("sha512")
                && !lower.contains("sha256")
        }),
        ProtonSource::ProtonCachyOs => {
            // Prefer standard SLR x86_64 archive (compatible across all x86_64 CPUs)
            find_matching(&|name| {
                let lower = name.to_lowercase();
                lower.contains("slr")
                    && lower.ends_with("-x86_64.tar.xz")
                    && !lower.contains("llvm")
            })
            .or_else(|| {
                find_matching(&|name| {
                    let lower = name.to_lowercase();
                    lower.contains("slr")
                        && lower.contains("x86_64")
                        && !lower.contains("v3")
                        && !lower.contains("v4")
                        && !lower.contains("arm64")
                        && (lower.ends_with(".tar.xz") || lower.ends_with(".tar.gz") || lower.ends_with(".tar.zst"))
                })
            })
            .or_else(|| {
                find_matching(&|name| {
                    let lower = name.to_lowercase();
                    lower.contains("x86_64")
                        && !lower.contains("arm64")
                        && (lower.ends_with(".tar.xz") || lower.ends_with(".tar.gz") || lower.ends_with(".tar.zst"))
                })
            })
        }
    }
}

pub fn fetch_releases(source: ProtonSource, limit: usize) -> Result<Vec<ProtonReleaseInfo>, String> {
    let client = reqwest::blocking::Client::builder()
        .user_agent("Theophany")
        .build()
        .map_err(|e| format!("HTTP client error: {}", e))?;

    let api_url = format!(
        "https://api.github.com/repos/{}/releases?per_page={}",
        source.github_repo(),
        limit.max(1)
    );

    let releases: Vec<serde_json::Value> = client
        .get(&api_url)
        .send()
        .map_err(|e| format!("Failed to query GitHub releases for {}: {}", source.display_name(), e))?
        .error_for_status()
        .map_err(|e| format!("GitHub API error for {}: {}", source.display_name(), e))?
        .json()
        .map_err(|e| format!("Invalid GitHub JSON for {}: {}", source.display_name(), e))?;

    let mut result = Vec::new();
    for rel in releases {
        if rel.get("draft").and_then(|d| d.as_bool()).unwrap_or(false) {
            continue;
        }
        let Some(tag_name) = rel.get("tag_name").and_then(|t| t.as_str()) else {
            continue;
        };
        let published_at = rel
            .get("published_at")
            .and_then(|p| p.as_str())
            .unwrap_or("")
            .to_string();
        let Some(assets) = rel.get("assets").and_then(|a| a.as_array()) else {
            continue;
        };
        let Some((asset_name, download_url, size_bytes)) = select_asset_for_source(source, assets) else {
            continue;
        };

        result.push(ProtonReleaseInfo {
            source: source.as_id().to_string(),
            tag_name: tag_name.to_string(),
            published_at,
            asset_name,
            download_url,
            size_bytes,
        });
    }

    Ok(result)
}

pub fn install_runner<F>(
    dir: &Path,
    release: &ProtonReleaseInfo,
    target_folder_name: &str,
    mut progress_cb: F,
) -> Result<String, String>
where
    F: FnMut(u64, u64, &str),
{
    if target_folder_name.is_empty()
        || target_folder_name.contains('/')
        || target_folder_name.contains('\\')
        || target_folder_name == "."
        || target_folder_name == ".."
    {
        return Err("Invalid target folder name".to_string());
    }

    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Failed to create compatibilitytools.d directory: {}", e))?;

    let op_id = Uuid::new_v4().to_string();
    let tmp_archive = dir.join(format!(".tmp_{}_{}", op_id, release.asset_name));
    let tmp_extract = dir.join(format!(".tmp_extract_{}", op_id));

    let result = (|| -> Result<String, String> {
        let client = reqwest::blocking::Client::builder()
            .user_agent("Theophany")
            .build()
            .map_err(|e| format!("HTTP client error: {}", e))?;

        let mut resp = client
            .get(&release.download_url)
            .send()
            .map_err(|e| format!("Download request failed: {}", e))?
            .error_for_status()
            .map_err(|e| format!("Download server error: {}", e))?;

        let total_bytes = resp.content_length().unwrap_or(release.size_bytes);
        let mut file = std::fs::File::create(&tmp_archive)
            .map_err(|e| format!("Failed to create temporary archive: {}", e))?;

        let mut downloaded: u64 = 0;
        let mut buffer = [0u8; 65536];
        let mut last_report: u64 = 0;

        progress_cb(0, total_bytes, "Downloading...");

        loop {
            let n = resp
                .read(&mut buffer)
                .map_err(|e| format!("Error reading download stream: {}", e))?;
            if n == 0 {
                break;
            }
            file.write_all(&buffer[..n])
                .map_err(|e| format!("Error writing temporary archive: {}", e))?;
            downloaded += n as u64;

            if downloaded - last_report >= 512 * 1024 || (total_bytes > 0 && downloaded >= total_bytes) {
                progress_cb(downloaded, total_bytes, "Downloading...");
                last_report = downloaded;
            }
        }
        drop(file);

        progress_cb(total_bytes.max(downloaded), total_bytes.max(downloaded), "Extracting archive...");

        std::fs::create_dir_all(&tmp_extract)
            .map_err(|e| format!("Failed to create extraction staging directory: {}", e))?;

        let output = std::process::Command::new("tar")
            .arg("-xf")
            .arg(&tmp_archive)
            .arg("-C")
            .arg(&tmp_extract)
            .output()
            .map_err(|e| format!("Failed to invoke tar: {}", e))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("Archive extraction failed: {}", stderr.trim()));
        }

        let _ = std::fs::remove_file(&tmp_archive);

        // Find the extracted root directory inside tmp_extract
        let subdirs: Vec<PathBuf> = std::fs::read_dir(&tmp_extract)
            .map_err(|e| format!("Failed to inspect extracted directory: {}", e))?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();

        let extracted_root = if subdirs.len() == 1 {
            subdirs[0].clone()
        } else {
            tmp_extract.clone()
        };

        // Write .theophany_version marker inside the extracted runner folder
        let meta = TheophanyProtonMeta {
            tag_name: release.tag_name.clone(),
            source: release.source.clone(),
            asset_name: release.asset_name.clone(),
            installed_at: chrono::Utc::now().to_rfc3339(),
        };
        if let Ok(meta_json) = serde_json::to_string_pretty(&meta) {
            let _ = std::fs::write(extracted_root.join(".theophany_version"), meta_json);
        }

        progress_cb(total_bytes.max(downloaded), total_bytes.max(downloaded), "Finalizing installation...");

        let target_path = dir.join(target_folder_name);
        let backup_path = dir.join(format!(".tmp_old_{}", op_id));

        if target_path.exists() || target_path.is_symlink() {
            std::fs::rename(&target_path, &backup_path)
                .map_err(|e| format!("Failed to move existing runner aside: {}", e))?;
        }

        if let Err(e) = std::fs::rename(&extracted_root, &target_path) {
            // Attempt rollback
            if backup_path.exists() {
                let _ = std::fs::rename(&backup_path, &target_path);
            }
            return Err(format!("Failed to install runner to {:?}: {}", target_path, e));
        }

        if backup_path.exists() {
            let _ = std::fs::remove_dir_all(&backup_path);
        }

        Ok(release.tag_name.clone())
    })();

    // Clean up any leftover temp files/dirs on failure or success
    if tmp_archive.exists() {
        let _ = std::fs::remove_file(&tmp_archive);
    }
    if tmp_extract.exists() {
        let _ = std::fs::remove_dir_all(&tmp_extract);
    }

    result
}

pub fn remove_runner(dir: &Path, folder_name: &str) -> Result<(), String> {
    if folder_name.is_empty()
        || folder_name.contains('/')
        || folder_name.contains('\\')
        || folder_name == "."
        || folder_name == ".."
        || folder_name.starts_with('.')
    {
        return Err("Invalid runner folder name".to_string());
    }

    let target = dir.join(folder_name);
    if !target.exists() && !target.is_symlink() {
        return Err("Runner folder does not exist".to_string());
    }

    if target.is_symlink() {
        std::fs::remove_file(&target)
            .map_err(|e| format!("Failed to remove runner symlink: {}", e))?;
    } else {
        std::fs::remove_dir_all(&target)
            .map_err(|e| format!("Failed to remove runner directory: {}", e))?;
    }

    Ok(())
}

pub fn open_compatibility_tools_dir(dir: &Path) -> Result<(), String> {
    if !dir.exists() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Failed to create directory: {}", e))?;
    }
    let path_str = dir.to_string_lossy().to_string();
    let is_flatpak = Path::new("/.flatpak-info").exists();

    let status = if is_flatpak {
        std::process::Command::new("flatpak-spawn")
            .arg("--host")
            .arg("xdg-open")
            .arg(&path_str)
            .spawn()
    } else {
        std::process::Command::new("xdg-open")
            .arg(&path_str)
            .spawn()
    };

    status
        .map(|_| ())
        .map_err(|e| format!("Failed to open folder: {}", e))
}
