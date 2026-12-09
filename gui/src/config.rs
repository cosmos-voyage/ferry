use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::i18n::Lang;
use crate::theme::ThemeChoice;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub theme: ThemeChoice,
    pub language: Lang,
    pub send_addr: String,
    pub streams: u16,
    pub recv_dir: PathBuf,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::Light,
            language: Lang::Zh,
            send_addr: ":9000".to_owned(),
            streams: 4,
            recv_dir: default_downloads(),
        }
    }
}

impl Config {
    pub fn sanitize(&mut self) {
        if !(1..=32).contains(&self.streams) {
            self.streams = 4;
        }
        if self.send_addr.trim().is_empty() {
            self.send_addr = ":9000".to_owned();
        }
        if self.recv_dir.as_os_str().is_empty() {
            self.recv_dir = default_downloads();
        }
    }

    pub fn save(&self) -> Result<()> {
        let path = config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("无法创建配置目录：{}", parent.display()))?;
        }
        let text = toml::to_string_pretty(self).context("序列化配置失败")?;
        let temp = path.with_extension("toml.tmp");
        fs::write(&temp, text).with_context(|| format!("写入配置失败：{}", temp.display()))?;
        #[cfg(windows)]
        {
            let _ = fs::remove_file(&path);
        }
        fs::rename(&temp, &path).with_context(|| format!("替换配置失败：{}", path.display()))?;
        Ok(())
    }
}

pub struct LoadedConfig {
    pub config: Config,
    pub path: PathBuf,
    pub error: Option<String>,
}

pub fn load() -> LoadedConfig {
    let path = config_path();
    let mut config = match fs::read_to_string(&path) {
        Ok(text) => match toml::from_str::<Config>(&text) {
            Ok(config) => config,
            Err(err) => {
                let mut fallback = Config::default();
                fallback.sanitize();
                return LoadedConfig {
                    config: fallback,
                    path,
                    error: Some(err.to_string()),
                };
            }
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Config::default(),
        Err(err) => {
            let mut fallback = Config::default();
            fallback.sanitize();
            return LoadedConfig {
                config: fallback,
                path,
                error: Some(err.to_string()),
            };
        }
    };
    config.sanitize();
    LoadedConfig {
        config,
        path,
        error: None,
    }
}

pub fn config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("ferry")
        .join("config.toml")
}

pub fn default_downloads() -> PathBuf {
    dirs::download_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join("Downloads")))
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip() {
        let config = Config {
            theme: ThemeChoice::Dark,
            language: Lang::En,
            send_addr: "10.0.0.2:9100".to_owned(),
            streams: 8,
            recv_dir: PathBuf::from("/tmp/ferry-test"),
        };
        let text = toml::to_string_pretty(&config).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back.theme, ThemeChoice::Dark);
        assert_eq!(back.language, Lang::En);
        assert_eq!(back.send_addr, "10.0.0.2:9100");
        assert_eq!(back.streams, 8);
        assert_eq!(back.recv_dir, PathBuf::from("/tmp/ferry-test"));
    }

    #[test]
    fn sanitize_clamps_streams() {
        let mut config = Config {
            streams: 99,
            send_addr: "   ".to_owned(),
            recv_dir: PathBuf::new(),
            ..Config::default()
        };
        config.sanitize();
        assert_eq!(config.streams, 4);
        assert_eq!(config.send_addr, ":9000");
        assert!(!config.recv_dir.as_os_str().is_empty());
    }
}
