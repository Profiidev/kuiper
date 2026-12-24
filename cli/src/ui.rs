//! Spinners on a terminal, plain lines on stderr otherwise.
use std::fmt::Display;

use cliclack::ProgressBar;

#[derive(Clone, Copy)]
pub struct Ui {
  pub tty: bool,
}

pub struct Step(Option<ProgressBar>);

impl Ui {
  pub fn step(&self, message: impl Display) -> Step {
    if self.tty {
      let spinner = cliclack::spinner();
      spinner.start(message);
      Step(Some(spinner))
    } else {
      eprintln!("{message}");
      Step(None)
    }
  }

  pub fn info(&self, message: impl Display) {
    if self.tty {
      let _ = cliclack::log::info(message);
    } else {
      eprintln!("{message}");
    }
  }

  pub fn warn(&self, message: impl Display) {
    if self.tty {
      let _ = cliclack::log::warning(message);
    } else {
      eprintln!("Warning: {message}");
    }
  }

  /// Runs `task` as one step, its spinner ends with `done` or the error.
  pub async fn task<T, E: Display>(
    &self,
    message: impl Display,
    done: impl Display,
    task: impl Future<Output = Result<T, E>>,
  ) -> Result<T, E> {
    let step = self.step(message);
    match task.await {
      Ok(value) => {
        step.done(done);
        Ok(value)
      }
      Err(e) => {
        step.fail(&e);
        Err(e)
      }
    }
  }
}

impl Step {
  pub fn update(&self, message: impl Display) {
    match &self.0 {
      Some(spinner) => spinner.set_message(message),
      None => eprintln!("{message}"),
    }
  }

  pub fn done(self, message: impl Display) {
    match self.0 {
      Some(spinner) => spinner.stop(message),
      None => eprintln!("{message}"),
    }
  }

  pub fn fail(self, message: impl Display) {
    if let Some(spinner) = self.0 {
      spinner.error(message);
    }
  }
}
