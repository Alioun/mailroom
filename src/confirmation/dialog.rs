//! The macOS dialog that asks a person to approve in local web mode, where no pinned
//! helper is installed.
//!
//! `/usr/bin/osascript`, which belongs to the system, shows it. The script and the exact
//! text go through stdin, argv is fixed and the child gets an empty environment, so a
//! script in the page can neither answer nor change what the dialog says. Another
//! program that runs as the same user could still press the button.
use super::{Backend, NO_DIALOG, Outcome};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

/// What the dialog says in one language.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Wording {
    pub title: String,
    /// One sentence below the title.
    pub detail: String,
    /// Every action the approval covers.
    pub actions: Vec<String>,
}
/// The language of the Mac decides which wording shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Summary {
    pub en: Wording,
    pub de: Wording,
}

/// Follows the assignment of the summary to `text`. Return and Escape cancel.
const SCRIPT: &str = include_str!("dialog.js");

fn script(summary: &Summary) -> Result<String, String> {
    let text = serde_json::to_string(summary).map_err(|_| "Dialog encoding")?;
    Ok(format!("const text = {text};\n{SCRIPT}"))
}

/// Shows a summary to a person and waits at most `patience` for the answer.
pub(crate) trait Dialog: Send {
    fn ask(&self, summary: &Summary, patience: Duration) -> Result<Outcome, String>;
}

pub(crate) struct SystemDialog {
    program: &'static str,
}
impl SystemDialog {
    pub fn new() -> Self {
        Self {
            // No test may ever open a dialog.
            program: if cfg!(test) {
                "/nonexistent"
            } else {
                "/usr/bin/osascript"
            },
        }
    }
}
impl Dialog for SystemDialog {
    fn ask(&self, summary: &Summary, patience: Duration) -> Result<Outcome, String> {
        let script = script(summary)?;
        let mut child = Command::new(self.program)
            .args(["-l", "JavaScript", "-"])
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| NO_DIALOG)?;
        let written = (child.stdin.take()).map(|mut pipe| pipe.write_all(script.as_bytes()));
        let deadline = Instant::now() + patience;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Ok(Outcome::Cancelled);
                }
            }
        };
        let mut said = String::new();
        (child.stdout.take().ok_or(NO_DIALOG)?)
            .take(64)
            .read_to_string(&mut said)
            .map_err(|_| NO_DIALOG)?;
        match said.trim() {
            _ if !status.success() || !matches!(written, Some(Ok(()))) => Err(NO_DIALOG.into()),
            "approved" => Ok(Outcome::Approved),
            "cancelled" => Ok(Outcome::Cancelled),
            _ => Err(NO_DIALOG.into()),
        }
    }
}

/// Approves nothing itself, because the dialog asks before `confirm`.
pub(crate) struct Beforehand;
impl Backend for Beforehand {
    fn available(&self) -> Result<(), String> {
        Ok(())
    }
    fn synthetic(&self) -> bool {
        false
    }
    fn exchange(&mut self, _: &[u8], _: &[u8; 32]) -> Result<Vec<u8>, String> {
        Err("Nobody approved this in the dialog".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn summary() -> Summary {
        let wording = |title: &str| Wording {
            title: title.into(),
            detail: "detail".into(),
            actions: vec!["\"; doShell('x') //\u{2028}</script>".into()],
        };
        Summary {
            en: wording("Approve 1 action?"),
            de: wording("1 Aktion freigeben?"),
        }
    }
    /// A stand-in for `osascript`, so no test opens a dialog.
    fn program(body: &str) -> SystemDialog {
        let dir = Box::leak(Box::new(tempfile::tempdir().unwrap()));
        let path = dir.path().join("dialog");
        std::fs::write(&path, format!("#!/bin/sh\n/bin/cat >/dev/null\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        SystemDialog {
            program: Box::leak(path.to_str().unwrap().to_owned().into_boxed_str()),
        }
    }

    #[test]
    fn only_a_clear_yes_approves() {
        let ask = |body| program(body).ask(&summary(), Duration::from_secs(20));
        assert_eq!(ask("echo approved"), Ok(Outcome::Approved));
        assert_eq!(ask("echo cancelled"), Ok(Outcome::Cancelled));
        for broken in ["", "echo yes", "echo approved; exit 1", "exit 1"] {
            assert!(ask(broken).is_err(), "{broken}");
        }
        let slow = program("exec /bin/sleep 60").ask(&summary(), Duration::from_millis(200));
        assert_eq!(slow, Ok(Outcome::Cancelled), "nobody answered");
    }

    #[test]
    fn the_text_stays_data_in_the_script() {
        let script = script(&summary()).unwrap();
        let (first, rest) = script.split_once('\n').unwrap();
        assert_eq!(rest, SCRIPT);
        let text = first.strip_prefix("const text = ").unwrap();
        let read: Summary = serde_json::from_str(text.strip_suffix(';').unwrap()).unwrap();
        assert_eq!(read, summary());
    }
}
