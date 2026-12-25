//! Pushes local images with the docker CLI. The registry login lives in a temporary docker
//! config, the one of the user stays untouched.
use std::{path::PathBuf, process::Stdio};

use centaurus::{bail, error::Result};
use tokio::{io::AsyncWriteExt, process::Command};

pub struct Docker {
  pub bin: PathBuf,
}

impl Default for Docker {
  fn default() -> Self {
    Self {
      bin: "docker".into(),
    }
  }
}

/// The tag of a local image reference, `latest` if it has none.
pub fn tag_of(image: &str) -> &str {
  let image = image.split('@').next().unwrap_or(image);
  // a colon before the last slash belongs to a registry port
  let name = image.rsplit('/').next().unwrap_or(image);
  match name.split_once(':') {
    Some((_, tag)) if !tag.is_empty() => tag,
    _ => "latest",
  }
}

impl Docker {
  async fn run(&self, args: &[&str], stdin: Option<&str>) -> Result<String> {
    let mut child = Command::new(&self.bin)
      .args(args)
      .stdin(if stdin.is_some() {
        Stdio::piped()
      } else {
        Stdio::null()
      })
      .stdout(Stdio::piped())
      .stderr(Stdio::piped())
      .kill_on_drop(true)
      .spawn()
      .map_err(|e| centaurus::anyhow!("Failed to run docker: {e}"))?;
    if let Some(input) = stdin
      && let Some(mut pipe) = child.stdin.take()
    {
      pipe.write_all(input.as_bytes()).await?;
    }
    let output = child.wait_with_output().await?;
    if !output.status.success() {
      let stderr = String::from_utf8_lossy(&output.stderr);
      // the command, behind a `--config <dir>`
      let command = args
        .iter()
        .find(|a| !a.starts_with('-') && !a.starts_with('/'));
      bail!(
        "docker {} failed: {}",
        command.unwrap_or(&""),
        stderr.trim()
      );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
  }

  /// `name@digest` references of the registries a local image came from, `None` if there is no
  /// such image.
  pub async fn repo_digests(&self, image: &str) -> Option<Vec<String>> {
    let out = self
      .run(
        &[
          "image",
          "inspect",
          "--format",
          "{{json .RepoDigests}}",
          image,
        ],
        None,
      )
      .await
      .ok()?;
    serde_json::from_str(out.trim()).ok()
  }

  /// The TCP ports a local image declares with `EXPOSE`.
  pub async fn exposed_ports(&self, image: &str) -> Option<Vec<u16>> {
    let out = self
      .run(
        &[
          "image",
          "inspect",
          "--format",
          "{{json .Config.ExposedPorts}}",
          image,
        ],
        None,
      )
      .await
      .ok()?;
    Some(crate::registry::ports(
      &serde_json::from_str(out.trim()).ok()?,
    ))
  }

  /// Tags `local` as `target` and pushes it to `registry` with the access token.
  pub async fn push(&self, registry: &str, token: &str, local: &str, target: &str) -> Result<()> {
    let config = tempfile::tempdir()?;
    let config = config.path().to_string_lossy();
    // the token only ever goes through stdin
    self
      .run(
        &[
          "--config",
          &config,
          "login",
          registry,
          "-u",
          "token",
          "--password-stdin",
        ],
        Some(token),
      )
      .await?;
    self.run(&["tag", local, target], None).await?;
    self
      .run(&["--config", &config, "push", target], None)
      .await?;
    Ok(())
  }
}

#[cfg(test)]
pub mod test {
  use std::{os::unix::fs::PermissionsExt, path::Path};

  use super::*;

  /// A fake docker that logs its args and stdin to `log`, and fails for `fail` as first arg.
  /// `image inspect` prints the file `digests`, or fails without it.
  pub fn fake(dir: &Path, fail: &str) -> Docker {
    let bin = dir.join("docker");
    let log = dir.join("log");
    std::fs::write(
      &bin,
      format!(
        "#!/bin/sh\n\
         echo \"$@\" >> '{log}'\n\
         [ \"$1\" = --config ] && cmd=$3 || cmd=$1\n\
         if [ \"$cmd\" = login ]; then echo \"stdin=$(cat)\" >> '{log}'; fi\n\
         if [ \"$cmd\" = image ]; then [ -f '{digests}' ] && cat '{digests}' && exit 0; echo 'No such image' >&2; exit 1; fi\n\
         if [ \"$cmd\" = '{fail}' ]; then echo 'no such image' >&2; exit 1; fi\n",
        log = log.display(),
        digests = dir.join("digests").display(),
      ),
    )
    .unwrap();
    // a local image built here, from no registry
    std::fs::write(dir.join("digests"), "[]").unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    Docker { bin }
  }

  pub fn log(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join("log"))
      .unwrap_or_default()
      .lines()
      .map(|l| {
        // the temp config dir differs per run
        let mut parts: Vec<&str> = l.split(' ').collect();
        if parts.first() == Some(&"--config") {
          parts[1] = "CFG";
        }
        parts.join(" ")
      })
      .collect()
  }

  #[test]
  fn tags_of_references() {
    for (image, tag) in [
      ("app", "latest"),
      ("app:v2", "v2"),
      ("app:", "latest"),
      ("ghcr.io/org/app:1.0", "1.0"),
      ("localhost:5000/app", "latest"),
      ("localhost:5000/app:dev", "dev"),
      ("app:v1@sha256:abc", "v1"),
      ("app@sha256:abc", "latest"),
    ] {
      assert_eq!(tag_of(image), tag, "{image}");
    }
  }

  #[tokio::test]
  async fn push_logs_in_tags_and_pushes() {
    let dir = tempfile::tempdir().unwrap();
    let docker = fake(dir.path(), "none");
    docker
      .push("r.io", "kpr_secret", "app:v2", "r.io/web:v2")
      .await
      .unwrap();
    assert_eq!(
      log(dir.path()),
      [
        "--config CFG login r.io -u token --password-stdin",
        "stdin=kpr_secret",
        "tag app:v2 r.io/web:v2",
        "--config CFG push r.io/web:v2",
      ]
    );
  }

  #[tokio::test]
  async fn failures_stop_with_stderr() {
    let dir = tempfile::tempdir().unwrap();
    let docker = fake(dir.path(), "tag");
    let err = docker
      .push("r.io", "kpr_t", "missing", "r.io/web:latest")
      .await
      .unwrap_err();
    assert!(
      err.to_string().contains("docker tag failed: no such image"),
      "{err}"
    );
    assert!(!log(dir.path()).iter().any(|l| l.contains("push")));

    let missing = Docker {
      bin: dir.path().join("nope"),
    };
    let err = missing.push("r", "t", "a", "b").await.unwrap_err();
    assert!(err.to_string().contains("Failed to run docker"), "{err}");
  }
}
