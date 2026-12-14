#![allow(non_snake_case)]
use qmetaobject::prelude::*;
use std::cell::RefCell;
use std::sync::mpsc;

use crate::core::proton::{
    self, ProtonReleaseInfo, ProtonSource,
};

enum AsyncProtonMsg {
    ReleasesFetched(String),
    DownloadProgress(String, f32, String, String),
    InstallFinished(bool, String, String),
    RunnerRemoved(bool, String),
    ErrorOccurred(String),
}

#[derive(QObject, Default)]
pub struct ProtonManager {
    base: qt_base_class!(trait QObject),

    getCompatibilityToolsDir: qt_method!(fn(&self) -> QString),
    listInstalledRunners: qt_method!(fn(&self) -> QString),
    fetchReleases: qt_method!(fn(&self)),
    installLatest: qt_method!(fn(&self, source: QString)),
    installSpecific: qt_method!(fn(&self, source: QString, tag_name: QString, as_latest: bool)),
    removeRunner: qt_method!(fn(&self, folder_name: QString)),
    openRunnersFolder: qt_method!(fn(&self)),
    checkAsyncResponses: qt_method!(fn(&mut self)),

    releasesFetched: qt_signal!(json: QString),
    downloadProgress: qt_signal!(channel: QString, progress: f32, size_text: QString, status: QString),
    installFinished: qt_signal!(success: bool, channel: QString, message: QString),
    runnerRemoved: qt_signal!(success: bool, message: QString),
    errorOccurred: qt_signal!(message: QString),

    tx: RefCell<Option<mpsc::Sender<AsyncProtonMsg>>>,
    rx: RefCell<Option<mpsc::Receiver<AsyncProtonMsg>>>,
    cached_releases: std::sync::Arc<std::sync::Mutex<Vec<ProtonReleaseInfo>>>,
}

fn format_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "0 MB".to_string();
    }
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 {
        format!("{:.2} GB", mb / 1024.0)
    } else {
        format!("{:.1} MB", mb)
    }
}

impl ProtonManager {
    fn ensure_channels(&self) {
        if self.tx.borrow().is_none() {
            let (tx, rx) = mpsc::channel();
            *self.tx.borrow_mut() = Some(tx);
            *self.rx.borrow_mut() = Some(rx);
        }
    }

    fn getCompatibilityToolsDir(&self) -> QString {
        proton::get_compatibility_tools_dir()
            .to_string_lossy()
            .to_string()
            .into()
    }

    fn listInstalledRunners(&self) -> QString {
        let dir = proton::get_compatibility_tools_dir();
        let runners = proton::list_installed_runners(&dir);
        serde_json::to_string(&runners)
            .unwrap_or_else(|_| "[]".to_string())
            .into()
    }

    fn fetchReleases(&self) {
        self.ensure_channels();
        let Some(tx) = self.tx.borrow().as_ref().cloned() else {
            return;
        };
        let cache = self.cached_releases.clone();

        std::thread::spawn(move || {
            let ge_res = proton::fetch_releases(ProtonSource::GeProton, 15);
            let cachy_res = proton::fetch_releases(ProtonSource::ProtonCachyOs, 15);

            let mut all_releases = Vec::new();
            let mut errors = Vec::new();

            let ge_list = match ge_res {
                Ok(list) => {
                    all_releases.extend(list.clone());
                    list
                }
                Err(e) => {
                    errors.push(e);
                    Vec::new()
                }
            };

            let cachy_list = match cachy_res {
                Ok(list) => {
                    all_releases.extend(list.clone());
                    list
                }
                Err(e) => {
                    errors.push(e);
                    Vec::new()
                }
            };

            if let Ok(mut guard) = cache.lock() {
                *guard = all_releases;
            }

            if ge_list.is_empty() && cachy_list.is_empty() && !errors.is_empty() {
                let _ = tx.send(AsyncProtonMsg::ErrorOccurred(errors.join(" | ")));
                return;
            }

            let payload = serde_json::json!({
                "ge_proton": ge_list,
                "proton_cachyos": cachy_list,
                "warnings": errors,
            });
            let _ = tx.send(AsyncProtonMsg::ReleasesFetched(payload.to_string()));
        });
    }

    fn installLatest(&self, source: QString) {
        self.install_internal(source.to_string(), None, true);
    }

    fn installSpecific(&self, source: QString, tag_name: QString, as_latest: bool) {
        self.install_internal(source.to_string(), Some(tag_name.to_string()), as_latest);
    }

    fn install_internal(&self, source_str: String, tag_opt: Option<String>, as_latest: bool) {
        self.ensure_channels();
        let Some(tx) = self.tx.borrow().as_ref().cloned() else {
            return;
        };

        let Some(source) = ProtonSource::from_str(&source_str) else {
            let _ = tx.send(AsyncProtonMsg::InstallFinished(
                false,
                source_str,
                "Unknown Proton source".to_string(),
            ));
            return;
        };

        let cache = self.cached_releases.clone();
        std::thread::spawn(move || {
            let channel_name = if as_latest {
                source.latest_folder_name().to_string()
            } else {
                tag_opt
                    .clone()
                    .unwrap_or_else(|| source.latest_folder_name().to_string())
            };

            // Try to find release in cache first, otherwise fetch from GitHub
            let release_opt = {
                let guard = cache.lock().ok();
                guard.and_then(|list| {
                    list.iter()
                        .find(|r| {
                            r.source == source.as_id()
                                && match &tag_opt {
                                    Some(tag) => r.tag_name == *tag,
                                    None => true,
                                }
                        })
                        .cloned()
                })
            };

            let release = match release_opt {
                Some(r) => r,
                None => match proton::fetch_releases(source, 15) {
                    Ok(list) => {
                        let found = match &tag_opt {
                            Some(tag) => list.into_iter().find(|r| r.tag_name == *tag),
                            None => list.into_iter().next(),
                        };
                        match found {
                            Some(r) => r,
                            None => {
                                let _ = tx.send(AsyncProtonMsg::InstallFinished(
                                    false,
                                    channel_name,
                                    "Matching release not found on GitHub".to_string(),
                                ));
                                return;
                            }
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(AsyncProtonMsg::InstallFinished(false, channel_name, e));
                        return;
                    }
                },
            };

            let target_folder = if as_latest {
                source.latest_folder_name().to_string()
            } else {
                release.tag_name.clone()
            };

            let dir = proton::get_compatibility_tools_dir();
            let tx_prog = tx.clone();
            let prog_channel = target_folder.clone();

            match proton::install_runner(&dir, &release, &target_folder, |downloaded, total, status| {
                let progress = if total > 0 {
                    (downloaded as f32 / total as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let size_text = if total > 0 {
                    format!("{} / {}", format_bytes(downloaded), format_bytes(total))
                } else {
                    format_bytes(downloaded)
                };
                let _ = tx_prog.send(AsyncProtonMsg::DownloadProgress(
                    prog_channel.clone(),
                    progress,
                    size_text,
                    status.to_string(),
                ));
            }) {
                Ok(tag) => {
                    let _ = tx.send(AsyncProtonMsg::InstallFinished(
                        true,
                        target_folder.clone(),
                        format!("Installed {} into {}", tag, target_folder),
                    ));
                }
                Err(e) => {
                    let _ = tx.send(AsyncProtonMsg::InstallFinished(false, target_folder, e));
                }
            }
        });
    }

    fn removeRunner(&self, folder_name: QString) {
        self.ensure_channels();
        let Some(tx) = self.tx.borrow().as_ref().cloned() else {
            return;
        };
        let folder = folder_name.to_string();
        std::thread::spawn(move || {
            let dir = proton::get_compatibility_tools_dir();
            match proton::remove_runner(&dir, &folder) {
                Ok(()) => {
                    let _ = tx.send(AsyncProtonMsg::RunnerRemoved(
                        true,
                        format!("Removed {}", folder),
                    ));
                }
                Err(e) => {
                    let _ = tx.send(AsyncProtonMsg::RunnerRemoved(false, e));
                }
            }
        });
    }

    fn openRunnersFolder(&self) {
        let dir = proton::get_compatibility_tools_dir();
        if let Err(e) = proton::open_compatibility_tools_dir(&dir) {
            self.errorOccurred(e.into());
        }
    }

    fn checkAsyncResponses(&mut self) {
        let messages: Vec<AsyncProtonMsg> = {
            let rx_borrow = self.rx.borrow();
            let Some(rx) = rx_borrow.as_ref() else {
                return;
            };
            let mut list = Vec::new();
            while let Ok(msg) = rx.try_recv() {
                list.push(msg);
            }
            list
        };

        for msg in messages {
            match msg {
                AsyncProtonMsg::ReleasesFetched(json) => {
                    self.releasesFetched(json.into());
                }
                AsyncProtonMsg::DownloadProgress(channel, progress, size_text, status) => {
                    self.downloadProgress(
                        channel.into(),
                        progress,
                        size_text.into(),
                        status.into(),
                    );
                }
                AsyncProtonMsg::InstallFinished(success, channel, message) => {
                    self.installFinished(success, channel.into(), message.into());
                }
                AsyncProtonMsg::RunnerRemoved(success, message) => {
                    self.runnerRemoved(success, message.into());
                }
                AsyncProtonMsg::ErrorOccurred(message) => {
                    self.errorOccurred(message.into());
                }
            }
        }
    }
}
