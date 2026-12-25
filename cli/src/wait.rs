//! Waits until the operator rolled out a deploy.
use std::time::Duration;

use centaurus::{bail, error::Result};
use tokio::time::{Instant, sleep};

use crate::{
  api::{Api, AppDetails},
  ui::Step,
};

#[derive(Debug, PartialEq)]
pub enum Rollout {
  Pending(String),
  Ready,
}

/// The state of the rollout. `before` is the handled redeploy request read before asking for a
/// redeploy: until it changes the operator did not pick up the request and `Ready` is stale.
/// Likewise `image`, a new image: `Ready` is stale until the operator resolved it.
pub fn rollout(app: &AppDetails, before: Option<&Option<String>>, image: Option<&str>) -> Rollout {
  let status = &app.status;
  if before.is_some_and(|before| *before == status.redeploy_at)
    || image.is_some_and(|image| status.image.as_deref() != Some(image))
  {
    return Rollout::Pending("Waiting for the operator".into());
  }
  let condition = |type_: &str| status.conditions.iter().find(|c| c.type_ == type_);
  if let Some(image) = condition("Image")
    && image.status == "False"
  {
    return Rollout::Pending(describe(&image.reason, &image.message));
  }
  match condition("Ready") {
    Some(c) if c.status == "True" => Rollout::Ready,
    Some(c) => Rollout::Pending(describe(&c.reason, &c.message)),
    None => Rollout::Pending("Waiting for the operator".into()),
  }
}

fn describe(reason: &str, message: &str) -> String {
  if message.is_empty() {
    reason.into()
  } else {
    format!("{reason}: {message}")
  }
}

/// Polls the app every `interval` until it is ready, showing the state on `step`.
pub async fn wait_ready(
  api: &Api,
  name: &str,
  before: Option<Option<String>>,
  image: Option<&str>,
  step: &Step,
  interval: Duration,
  timeout: Duration,
) -> Result<AppDetails> {
  let deadline = Instant::now() + timeout;
  let mut last = String::new();
  loop {
    let Some(app) = api.app(name).await? else {
      bail!("The app {name} disappeared");
    };
    match rollout(&app, before.as_ref(), image) {
      Rollout::Ready => return Ok(app),
      Rollout::Pending(state) => {
        if state != last {
          step.update(format!("Waiting for rollout: {state}"));
          last = state;
        }
      }
    }
    if Instant::now() >= deadline {
      bail!(
        "The app {name} was not ready after {}s: {last}",
        timeout.as_secs()
      );
    }
    sleep(interval).await;
  }
}

#[cfg(test)]
mod test {
  use serde_json::json;
  use url::Url;
  use wiremock::{Mock, MockServer, ResponseTemplate, matchers::path};

  use super::*;
  use crate::ui::Ui;

  fn app(redeploy_at: Option<&str>, conditions: serde_json::Value) -> AppDetails {
    serde_json::from_value(
      json!({ "status": { "redeployAt": redeploy_at, "conditions": conditions } }),
    )
    .unwrap()
  }

  fn ready(status: &str, reason: &str, message: &str) -> serde_json::Value {
    json!({ "type": "Ready", "status": status, "reason": reason, "message": message })
  }

  #[test]
  fn states_of_a_rollout() {
    let waiting = Rollout::Pending("Waiting for the operator".into());
    assert_eq!(rollout(&AppDetails::default(), None, None), waiting);
    assert_eq!(rollout(&app(None, json!([])), None, None), waiting);
    assert_eq!(
      rollout(
        &app(None, json!([ready("False", "Progressing", "")])),
        None,
        None
      ),
      Rollout::Pending("Progressing".into())
    );
    assert_eq!(
      rollout(
        &app(
          None,
          json!([ready("False", "Pending", "no ingress provider")])
        ),
        None,
        None
      ),
      Rollout::Pending("Pending: no ingress provider".into())
    );
    let image_failed = json!([
      { "type": "Image", "status": "False", "reason": "ResolveFailed", "message": "not found" },
      ready("True", "Ready", ""),
    ]);
    assert_eq!(
      rollout(&app(None, image_failed), None, None),
      Rollout::Pending("ResolveFailed: not found".into())
    );
    assert_eq!(
      rollout(&app(None, json!([ready("True", "Ready", "")])), None, None),
      Rollout::Ready
    );
  }

  #[test]
  fn redeploys_wait_for_a_new_request() {
    let done = json!([ready("True", "Ready", "")]);
    let old = Some("r1".to_string());
    assert_eq!(
      rollout(&app(Some("r1"), done.clone()), Some(&old), None),
      Rollout::Pending("Waiting for the operator".into())
    );
    assert_eq!(
      rollout(&app(None, done.clone()), Some(&None), None),
      Rollout::Pending("Waiting for the operator".into())
    );
    assert_eq!(
      rollout(&app(Some("r2"), done.clone()), Some(&old), None),
      Rollout::Ready
    );
    assert_eq!(
      rollout(&app(Some("r1"), done.clone()), Some(&None), None),
      Rollout::Ready
    );
  }

  #[test]
  fn image_changes_wait_for_the_new_image() {
    let mut app = app(None, json!([ready("True", "Ready", "")]));
    app.status.image = Some("nginx@sha256:old".into());
    assert_eq!(
      rollout(&app, None, Some("nginx@sha256:new")),
      Rollout::Pending("Waiting for the operator".into())
    );
    app.status.image = Some("nginx@sha256:new".into());
    assert_eq!(
      rollout(&app, None, Some("nginx@sha256:new")),
      Rollout::Ready
    );
  }

  async fn server(conditions: serde_json::Value) -> (MockServer, Api) {
    let server = MockServer::start().await;
    Mock::given(path("/api/apps/web"))
      .respond_with(
        ResponseTemplate::new(200)
          .set_body_json(json!({ "status": { "conditions": conditions, "urls": ["https://w"] } })),
      )
      .mount(&server)
      .await;
    let api = Api::new(Url::parse(&server.uri()).unwrap(), "kpr_t".into());
    (server, api)
  }

  #[tokio::test]
  async fn waits_until_ready() {
    let (_server, api) = server(json!([ready("True", "Ready", "")])).await;
    let step = Ui { tty: false }.step("deploy");
    let app = wait_ready(
      &api,
      "web",
      None,
      None,
      &step,
      Duration::ZERO,
      Duration::from_secs(5),
    )
    .await
    .unwrap();
    assert_eq!(app.status.urls, ["https://w"]);
  }

  #[tokio::test]
  async fn times_out_with_the_last_state() {
    let (server, api) = server(json!([ready("False", "Progressing", "")])).await;
    let step = Ui { tty: false }.step("deploy");
    let err = wait_ready(
      &api,
      "web",
      None,
      None,
      &step,
      Duration::from_millis(10),
      Duration::from_millis(50),
    )
    .await
    .unwrap_err();
    assert!(
      err.to_string().contains("not ready after 0s: Progressing"),
      "{err}"
    );
    assert!(server.received_requests().await.unwrap().len() > 1);
  }

  #[tokio::test]
  async fn a_deleted_app_stops_the_wait() {
    let server = MockServer::start().await;
    let api = Api::new(Url::parse(&server.uri()).unwrap(), "kpr_t".into());
    let step = Ui { tty: false }.step("deploy");
    let err = wait_ready(
      &api,
      "web",
      None,
      None,
      &step,
      Duration::ZERO,
      Duration::ZERO,
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("disappeared"), "{err}");
  }
}
