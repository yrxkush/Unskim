//! Platform boundary traits keeping macOS-specific OS glue separated from app logic.
//!
//! No Windows implementation exists yet; non-macOS targets compile cleanly with stub backends
//! so future ports swap only the module behind `#[cfg(target_os = ...)]`.

use std::path::Path;

use crate::window_blur::AppearanceCapabilities;

/// Window backdrop vibrancy and reduced-transparency detection.
pub trait PlatformAppearance {
    fn capabilities(&self) -> AppearanceCapabilities;
}

/// Native offscreen vector PDF exporter.
pub trait PlatformPdfExporter {
    fn render_html_to_pdf(&self, html: &str) -> Result<Vec<u8>, String>;
}

/// Local authenticated IPC transport (`AF_UNIX` on macOS; Named Pipe on future Windows ports).
pub trait PlatformIpcTransport {
    fn transport_name(&self) -> &'static str;
    fn socket_path(&self, app_data_dir: &Path) -> std::path::PathBuf;
}

/// Native file-manager reveal (`open -R` on macOS; `explorer /select,` on future Windows ports).
pub trait PlatformReveal {
    fn reveal_path(&self, path: &Path) -> Result<(), String>;
}

pub struct HostPlatform;

impl PlatformAppearance for HostPlatform {
    fn capabilities(&self) -> AppearanceCapabilities {
        crate::window_blur::get_capabilities()
    }
}

impl PlatformPdfExporter for HostPlatform {
    fn render_html_to_pdf(&self, html: &str) -> Result<Vec<u8>, String> {
        crate::pdf_export::render_html_to_pdf(html)
    }
}

impl PlatformIpcTransport for HostPlatform {
    fn transport_name(&self) -> &'static str {
        #[cfg(unix)]
        {
            "unix-socket"
        }
        #[cfg(not(unix))]
        {
            "named-pipe"
        }
    }

    fn socket_path(&self, app_data_dir: &Path) -> std::path::PathBuf {
        app_data_dir.join("ipc").join("unskim.sock")
    }
}

impl PlatformReveal for HostPlatform {
    fn reveal_path(&self, path: &Path) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            let status = std::process::Command::new("/usr/bin/open")
                .arg("-R")
                .arg(path)
                .status()
                .map_err(|err| format!("Could not open Finder: {err}"))?;
            if status.success() {
                Ok(())
            } else {
                Err("Finder could not reveal this path.".to_string())
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = path;
            Err("Reveal in file manager is only supported on macOS right now.".to_string())
        }
    }
}
