//! A text input in the style of cliclack that something else can finish, e.g. the browser
//! sending the login code while the user can still paste it. cliclack's own input blocks on
//! stdin and can not be stopped, a reader left behind would eat the keys of the next prompt.
use std::{
  future::Future,
  io::{self, Write},
};

use cliclack::{StringCursor, Theme, ThemeState};
use crossterm::{
  cursor,
  event::{Event, EventStream, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
  execute, terminal,
};
use futures_util::{Stream, StreamExt};

/// The default cliclack look.
struct Clack;
impl Theme for Clack {}

pub struct Field {
  prompt: String,
  placeholder: StringCursor,
  input: StringCursor,
}

#[derive(Debug, PartialEq)]
enum Action {
  Edit,
  Submit(String),
  Cancel,
}

impl Field {
  pub fn new(prompt: &str, placeholder: &str) -> Self {
    let mut field = Self {
      prompt: prompt.into(),
      placeholder: StringCursor::default(),
      input: StringCursor::default(),
    };
    field.placeholder.extend(placeholder);
    field
  }

  fn on(&mut self, key: KeyEvent) -> Action {
    // Windows also reports releases
    if key.kind == KeyEventKind::Release {
      return Action::Edit;
    }
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
      KeyCode::Esc => return Action::Cancel,
      KeyCode::Char('c') if ctrl => return Action::Cancel,
      KeyCode::Enter => {
        let value = self.input.to_string().trim().to_string();
        if !value.is_empty() {
          return Action::Submit(value);
        }
      }
      KeyCode::Char(c) if !ctrl => self.input.insert(c),
      KeyCode::Backspace => self.input.delete_left(),
      KeyCode::Delete => self.input.delete_right(),
      KeyCode::Left => self.input.move_left(),
      KeyCode::Right => self.input.move_right(),
      KeyCode::Home => self.input.move_home(),
      KeyCode::End => self.input.move_end(),
      _ => {}
    }
    Action::Edit
  }

  fn render(&self, state: &ThemeState) -> String {
    let theme = Clack;
    let mut frame = theme.format_header(state, &self.prompt);
    frame += &if self.input.is_empty() {
      theme.format_placeholder(state, &self.placeholder)
    } else {
      theme.format_input(state, &self.input)
    };
    frame + &theme.format_footer(state)
  }

  /// Shows `value` as the answer, e.g. how the input was finished.
  fn replace(&mut self, value: &str) {
    self.input.clear();
    self.input.extend(value);
  }
}

/// Draws frames in place of the previous one.
struct Screen<W> {
  out: W,
  lines: usize,
}

impl<W: Write> Screen<W> {
  fn draw(&mut self, frame: &str) -> io::Result<()> {
    // shortcut: lines wrapped by a narrow terminal are not counted, the frames are short
    for _ in 0..self.lines {
      write!(self.out, "\x1b[1A\x1b[2K")?;
    }
    // raw mode does not return the carriage on a newline
    write!(self.out, "\r{}", frame.replace('\n', "\r\n"))?;
    self.out.flush()?;
    self.lines = frame.lines().count();
    Ok(())
  }
}

/// Runs `field` until `check` accepts a submitted value, or `other` yields `Some` first
/// (`None` only ends that branch). `done` is shown as the answer in the second case.
async fn run<T, E, F>(
  mut field: Field,
  mut events: impl Stream<Item = io::Result<Event>> + Unpin,
  out: impl Write,
  other: impl Future<Output = Option<T>>,
  done: &str,
  mut check: impl FnMut(String) -> F,
) -> io::Result<T>
where
  F: Future<Output = Result<T, E>>,
  E: std::fmt::Display,
{
  let mut screen = Screen { out, lines: 0 };
  let mut state = ThemeState::Active;
  tokio::pin!(other);
  let mut other_open = true;
  loop {
    screen.draw(&field.render(&state))?;
    tokio::select! {
      result = &mut other, if other_open => match result {
        Some(value) => {
          field.replace(done);
          screen.draw(&field.render(&ThemeState::Submit))?;
          return Ok(value);
        }
        // it never yields again, the input stays
        None => other_open = false,
      },
      event = events.next() => {
        let key = match event {
          Some(Ok(Event::Key(key))) => key,
          Some(Ok(Event::Paste(text))) => {
            field.input.extend(&text);
            continue;
          }
          Some(Ok(_)) => continue,
          Some(Err(e)) => return Err(e),
          None => return Err(io::ErrorKind::UnexpectedEof.into()),
        };
        match field.on(key) {
          Action::Edit => {
            if matches!(state, ThemeState::Error(_)) {
              state = ThemeState::Active;
            }
          }
          Action::Cancel => {
            screen.draw(&field.render(&ThemeState::Cancel))?;
            return Err(io::ErrorKind::Interrupted.into());
          }
          Action::Submit(value) => match check(value).await {
            Ok(result) => {
              screen.draw(&field.render(&ThemeState::Submit))?;
              return Ok(result);
            }
            Err(e) => state = ThemeState::Error(e.to_string()),
          },
        }
      }
    }
  }
}

/// Restores the terminal, also when the prompt fails.
struct Raw;

impl Raw {
  fn enable() -> io::Result<Self> {
    terminal::enable_raw_mode()?;
    execute!(io::stderr(), cursor::Hide)?;
    Ok(Self)
  }
}

impl Drop for Raw {
  fn drop(&mut self) {
    let _ = execute!(io::stderr(), cursor::Show);
    let _ = terminal::disable_raw_mode();
  }
}

/// [`run`] on the terminal.
pub async fn input<T, E, F>(
  field: Field,
  other: impl Future<Output = Option<T>>,
  done: &str,
  check: impl FnMut(String) -> F,
) -> io::Result<T>
where
  F: Future<Output = Result<T, E>>,
  E: std::fmt::Display,
{
  let _raw = Raw::enable()?;
  run(field, EventStream::new(), io::stderr(), other, done, check).await
}

#[cfg(test)]
mod test {
  use std::future::{pending, ready};

  use crossterm::event::{KeyEventState, MediaKeyCode};
  use futures_util::stream;

  use super::*;

  fn key(code: KeyCode) -> io::Result<Event> {
    Ok(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)))
  }

  fn typed(text: &str) -> Vec<io::Result<Event>> {
    text.chars().map(|c| key(KeyCode::Char(c))).collect()
  }

  /// Keys, then a stream that never ends, like a terminal.
  fn keys(events: Vec<io::Result<Event>>) -> impl Stream<Item = io::Result<Event>> + Unpin {
    stream::iter(events).chain(stream::pending())
  }

  async fn check(code: String) -> Result<String, &'static str> {
    if code == "good" {
      Ok(format!("token-{code}"))
    } else {
      Err("Invalid code")
    }
  }

  fn field() -> Field {
    Field::new("Paste the code", "code")
  }

  async fn run_keys(
    events: Vec<io::Result<Event>>,
    other: impl Future<Output = Option<String>>,
  ) -> (io::Result<String>, String) {
    let mut out = Vec::new();
    let result = run(field(), keys(events), &mut out, other, "via browser", check).await;
    (result, String::from_utf8(out).unwrap())
  }

  #[test]
  fn editing_keys() {
    let mut field = field();
    for c in "abd".chars() {
      field.on(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    for code in [
      KeyCode::Left,
      KeyCode::Char('c'),
      KeyCode::End,
      KeyCode::Backspace,
      KeyCode::Home,
      KeyCode::Delete,
      KeyCode::Right,
      KeyCode::Media(MediaKeyCode::Play),
    ] {
      assert_eq!(
        field.on(KeyEvent::new(code, KeyModifiers::NONE)),
        Action::Edit
      );
    }
    assert_eq!(field.input.to_string(), "bc");
    // releases are no presses, a control char is no text
    let mut release = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE);
    release.kind = KeyEventKind::Release;
    release.state = KeyEventState::NONE;
    field.on(release);
    field.on(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    assert_eq!(
      field.on(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
      Action::Submit("bc".into())
    );
    assert_eq!(
      field.on(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
      Action::Cancel
    );
    assert_eq!(
      field.on(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
      Action::Cancel
    );
    // only blanks submit nothing
    field.replace("  ");
    assert_eq!(
      field.on(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
      Action::Edit
    );
  }

  /// `text` without the color codes a terminal gets.
  fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut escape = false;
    for c in text.chars() {
      match c {
        '\x1b' => escape = true,
        'm' if escape => escape = false,
        _ if !escape => out.push(c),
        _ => {}
      }
    }
    out
  }

  #[test]
  fn renders_like_cliclack() {
    let mut field = field();
    let frame = field.render(&ThemeState::Active);
    assert!(frame.contains("Paste the code"), "{frame}");
    assert!(frame.contains("code"), "{frame}");
    field.replace("abc");
    let frame = plain(&field.render(&ThemeState::Error("Invalid code".into())));
    assert!(
      frame.contains("abc") && frame.contains("Invalid code"),
      "{frame}"
    );
    assert_eq!(frame.lines().count(), 3);
  }

  #[tokio::test]
  async fn a_pasted_code_is_checked() {
    let mut events = typed("bad");
    events.push(key(KeyCode::Enter));
    events.extend((0..3).map(|_| key(KeyCode::Backspace)));
    events.push(Ok(Event::Paste("good".into())));
    events.push(key(KeyCode::Enter));
    let (result, out) = run_keys(events, pending()).await;
    assert_eq!(result.unwrap(), "token-good");
    assert!(out.contains("Invalid code"), "{out}");
    // frames replace each other and newlines return the carriage in raw mode
    assert!(out.contains("\x1b[1A\x1b[2K"), "{out}");
    assert!(!out.replace("\r\n", "").contains('\n'), "{out}");
  }

  #[tokio::test]
  async fn the_browser_finishes_the_input() {
    let (result, out) = run_keys(vec![], ready(Some("token-browser".into()))).await;
    assert_eq!(result.unwrap(), "token-browser");
    assert!(out.contains("via browser"), "{out}");
  }

  #[tokio::test]
  async fn a_failed_browser_leaves_the_input() {
    let mut events = typed("good");
    events.push(key(KeyCode::Enter));
    let (result, _) = run_keys(events, ready(None)).await;
    assert_eq!(result.unwrap(), "token-good");
  }

  #[tokio::test]
  async fn escape_and_closed_input_end_the_prompt() {
    let (result, out) = run_keys(vec![key(KeyCode::Esc)], pending()).await;
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
    assert!(out.contains("Operation cancelled."), "{out}");

    let mut out = Vec::new();
    let result = run(
      field(),
      stream::iter(typed("go")),
      &mut out,
      pending::<Option<String>>(),
      "",
      check,
    )
    .await;
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::UnexpectedEof);

    let (result, _) = run_keys(vec![Err(io::Error::other("tty gone"))], pending()).await;
    assert_eq!(result.unwrap_err().to_string(), "tty gone");
  }
}
