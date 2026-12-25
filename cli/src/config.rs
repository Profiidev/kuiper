use std::path::PathBuf;

use centaurus::{error::Result, eyre::ContextCompat};
use dirs::data_dir;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use url::Url;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Config {
  pub app_url: Url,
  pub token: Option<String>,
}

impl Config {
  fn path() -> Result<PathBuf> {
    let data_dir = data_dir().context("Could not determine the data directory")?;
    Ok(data_dir.join("kuiper").join("config.json"))
  }

  pub fn new(app_url: Url, token: Option<String>) -> Self {
    Self { app_url, token }
  }

  pub async fn load(path: Option<PathBuf>) -> Result<Option<Self>> {
    let path = path.map_or_else(Self::path, Ok)?;
    if !path.exists() {
      return Ok(None);
    }
    let data = tokio::fs::read_to_string(path).await?;
    Ok(serde_json::from_str(&data)?)
  }

  /// The file holds the token, so only its owner may read it.
  pub async fn save(&self, path: Option<PathBuf>) -> Result<()> {
    let path = path.map_or_else(Self::path, Ok)?;
    if let Some(parent) = path.parent() {
      tokio::fs::create_dir_all(parent).await?;
    }
    let data = serde_json::to_string_pretty(self)?;
    let mut options = tokio::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(path).await?;
    file.write_all(data.as_bytes()).await?;
    // tokio buffers the write, unflushed it may be lost on drop
    file.flush().await?;
    Ok(())
  }
}

#[cfg(test)]
mod test {
  use tempfile::TempDir;
  use url::Url;

  use super::Config;

  #[tokio::test]
  async fn save_load_round_trip_creates_parents() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("nested/dir/config.json");
    let config = Config::new(Url::parse("http://a/").unwrap(), Some("tok".into()));
    config.save(Some(path.clone())).await.unwrap();

    let loaded = Config::load(Some(path.clone())).await.unwrap().unwrap();
    assert_eq!(loaded, config);
    let raw: serde_json::Value =
      serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
      raw,
      serde_json::json!({ "app_url": "http://a/", "token": "tok" })
    );
    #[cfg(unix)]
    {
      use std::os::unix::fs::PermissionsExt;
      let mode = std::fs::metadata(&path).unwrap().permissions().mode();
      assert_eq!(mode & 0o777, 0o600);
    }
  }

  #[tokio::test]
  async fn save_overwrites_longer_content() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("config.json");
    let long = Config::new(Url::parse("http://a/").unwrap(), Some("x".repeat(200)));
    long.save(Some(path.clone())).await.unwrap();
    let short = Config::new(Url::parse("http://a/").unwrap(), None);
    short.save(Some(path.clone())).await.unwrap();
    assert_eq!(Config::load(Some(path)).await.unwrap().unwrap(), short);
  }

  #[tokio::test]
  async fn load_missing_is_none() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("nope.json");
    assert!(Config::load(Some(path)).await.unwrap().is_none());
  }

  #[tokio::test]
  async fn load_invalid_errors() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("config.json");
    for bad in ["{", "{}", r#"{"app_url": "not a url"}"#] {
      std::fs::write(&path, bad).unwrap();
      assert!(Config::load(Some(path.clone())).await.is_err(), "{bad}");
    }
    std::fs::write(&path, r#"{"app_url": "http://a/"}"#).unwrap();
    assert_eq!(Config::load(Some(path)).await.unwrap().unwrap().token, None);
  }
}
