//! Browser login: the frontend at `/auth/cli` sends a one-time code to a server on localhost,
//! which exchanges it for an access token. The code can also be pasted.
use std::io::Write;
use std::time::Duration;

use centaurus::{error::Result, eyre::ContextCompat};
use tokio::io::{self, AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::sleep;
use tokio::{select, spawn};
use url::Url;

use crate::{api::Api, ui::Ui};

/// Port the frontend sends the login code to (`http://localhost:47391?code=...`)
pub const CODE_SERVER_PORT: u16 = 47391;

pub async fn read_line(prompt: &str) -> Option<String> {
  print!("{prompt}");
  std::io::stdout().flush().ok()?;
  let mut lines = BufReader::new(io::stdin()).lines();
  lines
    .next_line()
    .await
    .ok()
    .flatten()
    .map(|l| l.trim().to_string())
}

pub async fn ask_url(ui: Ui) -> Url {
  ui.info("Enter the URL of the Kuiper instance.");
  loop {
    if let Some(input) = read_line("URL: ").await
      && let Ok(url) = Url::parse(&input)
    {
      return url;
    }
    ui.warn("Invalid URL");
  }
}

/// Logs in through the browser and returns the new access token.
pub async fn browser_login(ui: Ui, url: &Url) -> String {
  let login = url.join("auth/cli").unwrap_or_else(|_| url.clone());
  ui.info(format!("Opening the browser to log in: {login}"));
  if opener::open(login.as_str()).is_err() {
    ui.warn("Failed to open the browser, open the URL yourself.");
  }

  let mut server = match TcpListener::bind(("127.0.0.1", CODE_SERVER_PORT)).await {
    Ok(listener) => {
      ui.info("If the login does not finish by itself, paste the code shown in the browser.");
      CodeServer::new(listener, url.clone())
    }
    Err(e) => {
      ui.warn(format!(
        "Failed to wait for the browser ({e}), paste the code shown there."
      ));
      CodeServer::dummy()
    }
  };

  let token = loop {
    select! {
      Some(token) = server.wait_for_code() => break token,
      Some(code) = read_line("Code: ") => {
        match Api::request_token(url, &code).await {
          Ok(token) => break token,
          Err(_) => ui.warn("Invalid code, try again."),
        }
      }
    }
  };
  // the prompt line stays open when the browser finished the login
  println!();
  server.cleanup();
  token
}

pub struct CodeServer {
  receiver: oneshot::Receiver<Option<String>>,
  task: JoinHandle<()>,
}

impl CodeServer {
  pub fn new(listener: TcpListener, app_url: Url) -> Self {
    let (sender, receiver) = oneshot::channel();
    let task = spawn(async move {
      let _ = sender.send(code_server(listener, app_url).await.ok());
    });
    Self { receiver, task }
  }

  /// Never yields a code, for when the port is taken.
  pub fn dummy() -> Self {
    let (sender, receiver) = oneshot::channel();
    Self {
      receiver,
      task: spawn(async move {
        sleep(Duration::from_secs(u32::MAX.into())).await;
        drop(sender);
      }),
    }
  }

  pub fn cleanup(&self) {
    self.task.abort();
  }

  pub async fn wait_for_code(&mut self) -> Option<String> {
    (&mut self.receiver).await.ok().flatten()
  }
}

async fn code_server(listener: TcpListener, app_url: Url) -> Result<String> {
  let (mut stream, _) = listener.accept().await?;
  let (reader, mut writer) = stream.split();
  let mut request_line = String::new();
  BufReader::new(reader).read_line(&mut request_line).await?;

  let token = match parse_code(&request_line) {
    Ok(code) => Api::request_token(&app_url, &code).await,
    Err(e) => Err(e),
  };
  let (status, body) = if token.is_ok() {
    ("200 OK", "OK")
  } else {
    ("400 Bad Request", "Error")
  };
  let response = format!(
    "HTTP/1.1 {status}\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
Content-Length: {}\r\n\
Connection: close\r\n\
Access-Control-Allow-Origin: *\r\n\
\r\n\
{body}",
    body.len(),
  );
  writer.write_all(response.as_bytes()).await?;
  writer.flush().await?;
  let _ = stream.shutdown().await;
  token
}

/// The `code` query parameter of a request line like `GET /?code=xyz HTTP/1.1`.
fn parse_code(request_line: &str) -> Result<String> {
  let path = request_line
    .split_whitespace()
    .nth(1)
    .context("Invalid request")?;
  let url = Url::parse("http://localhost")?.join(path)?;
  let code = url
    .query_pairs()
    .find(|(k, _)| k == "code")
    .map(|(_, v)| v.into_owned())
    .filter(|c| !c.is_empty())
    .context("Code not found in the query")?;
  Ok(code)
}

#[cfg(test)]
mod test {
  use std::time::Duration;

  use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
  };
  use url::Url;
  use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path, query_param},
  };

  use super::{CodeServer, parse_code};

  #[test]
  fn parse_code_cases() {
    for (line, code) in [
      ("GET /?code=abc HTTP/1.1\r\n", "abc"),
      ("GET /?code=abc HTTP/1.1", "abc"),
      ("GET /callback?user=x&code=abc HTTP/1.1\r\n", "abc"),
      ("GET /?code=a%20b%26c HTTP/1.1\r\n", "a b&c"),
      ("GET /?code=first&code=second HTTP/1.1\r\n", "first"),
      ("OPTIONS /?code=abc HTTP/1.1\r\n", "abc"),
    ] {
      assert_eq!(parse_code(line).unwrap(), code, "{line:?}");
    }
    for line in [
      "",
      "GET",
      "GET / HTTP/1.1",
      "GET /?other=abc HTTP/1.1",
      "GET /?code= HTTP/1.1",
      "GET /?code HTTP/1.1",
      "\u{0}\u{1} garbage",
    ] {
      assert!(parse_code(line).is_err(), "{line:?}");
    }
  }

  async fn request(addr: std::net::SocketAddr, request: &str) -> String {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut res = String::new();
    stream.read_to_string(&mut res).await.unwrap();
    res
  }

  async fn server(app: &MockServer) -> (CodeServer, std::net::SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    (
      CodeServer::new(listener, Url::parse(&app.uri()).unwrap()),
      addr,
    )
  }

  #[tokio::test]
  async fn code_server_exchanges_code_for_token() {
    let app = MockServer::start().await;
    Mock::given(method("PUT"))
      .and(path("/api/cli"))
      .and(query_param("code", "abc"))
      .respond_with(ResponseTemplate::new(200).set_body_string("kpr_tok"))
      .expect(1)
      .mount(&app)
      .await;

    let (mut server, addr) = server(&app).await;
    let res = request(addr, "GET /?code=abc HTTP/1.1\r\nHost: localhost\r\n\r\n").await;
    assert!(res.starts_with("HTTP/1.1 200 OK\r\n"), "{res}");
    assert!(res.contains("Access-Control-Allow-Origin: *\r\n"));
    assert!(res.ends_with("\r\n\r\nOK"));
    assert_eq!(server.wait_for_code().await.as_deref(), Some("kpr_tok"));
  }

  #[tokio::test]
  async fn code_server_rejects_bad_requests() {
    let app = MockServer::start().await;
    for req in [
      "GET / HTTP/1.1\r\n\r\n",
      "GET /?code=unknown HTTP/1.1\r\n\r\n",
    ] {
      let (mut server, addr) = server(&app).await;
      let res = request(addr, req).await;
      assert!(res.starts_with("HTTP/1.1 400 Bad Request\r\n"), "{res}");
      assert!(res.ends_with("\r\n\r\nError"));
      assert_eq!(server.wait_for_code().await, None);
    }
  }

  #[tokio::test]
  async fn dummy_server_never_yields_until_cleanup() {
    let mut server = CodeServer::dummy();
    assert!(
      timeout(Duration::from_millis(50), server.wait_for_code())
        .await
        .is_err()
    );
    server.cleanup();
    assert_eq!(server.wait_for_code().await, None);
  }
}
