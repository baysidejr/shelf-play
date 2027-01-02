//! The computer itself, where the whole system is ours. `system/` in the repository makes that system. On
//! any other one, turning the computer off and updating it is not for this app to do.

use std::ffi::OsString;
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;

use contracts::{ComputerTask, ComputerView};
use serde::Deserialize;

use crate::connections::Connections;

/// A computer that goes to sleep may answer only after it wakes up.
const LIMIT: Duration = Duration::from_secs(20);

#[derive(Clone, Debug)]
pub struct Computer {
    /// The system writes here which versions there are, because only it may look.
    pub state: PathBuf,
    /// The program that takes the tasks, with its first arguments.
    pub control: Vec<OsString>,
    pub connections: Connections,
    /// Gets what opens protected discs, with its first arguments.
    pub disc_tool: Vec<OsString>,
}

impl Default for Computer {
    fn default() -> Self {
        Self {
            state: "/run/media-center/system.json".into(),
            control: vec!["systemctl".into()],
            connections: Connections::default(),
            disc_tool: vec!["/usr/libexec/media-center/discs".into()],
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    version: String,
    next: Option<String>,
    before: Option<String>,
}

const UPDATE: &str = "media-center-update.service";

impl Computer {
    pub fn is_ours(&self) -> bool {
        self.state.is_file()
    }

    /// `None` on a system that isn't ours.
    pub fn view(&self, data: &Path) -> Result<Option<ComputerView>> {
        let text = match std::fs::read(&self.state) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            text => text?,
        };
        let state: State = serde_json::from_slice(&text)?;
        let update = self.run(&["show", "--property=ActiveState", "--value", UPDATE])?;
        let is_updating = update == "activating";
        let percent = std::fs::read_to_string(self.state.with_file_name("update-percent"));
        Ok(Some(ComputerView {
            version: state.version,
            next: state.next,
            before: state.before,
            is_updating,
            update_percent: percent
                .ok()
                .filter(|_| is_updating)
                .and_then(|text| text.trim().parse().ok()),
            update_failed: update == "failed",
            free_bytes: desktop::free_space(data),
        }))
    }

    /// Fails with `NotFound` on a system that isn't ours.
    pub fn run_task(&self, task: ComputerTask) -> Result<()> {
        if !self.state.is_file() {
            return Err(ErrorKind::NotFound.into());
        }
        let arguments: &[&str] = match task {
            ComputerTask::Sleep => &["suspend"],
            ComputerTask::Restart => &["reboot"],
            ComputerTask::TurnOff => &["poweroff"],
            ComputerTask::Update => &["start", "--no-block", UPDATE],
            ComputerTask::GoBack => &["start", "--no-block", "media-center-go-back.service"],
        };
        self.run(arguments).map(drop)
    }

    pub(crate) fn run(&self, arguments: &[&str]) -> Result<String> {
        let (program, first) = self.control.split_first().ok_or(ErrorKind::NotFound)?;
        let mut command = std::process::Command::new(program);
        let output = desktop::output_within(command.args(first).args(arguments), LIMIT)?;
        if !output.status.success() {
            let why = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(Error::other(why));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_system_takes_tasks() {
        let folder = std::env::temp_dir().join(format!("computer-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let notes = folder.join("notes");
        let script = "echo \"$@\" >>\"$0\"; case \"$*\" in *poweroff*) echo no >&2; exit 1;; \
            *show*) echo activating;; esac";
        let computer = Computer {
            state: folder.join("system.json"),
            control: ["sh", "-c", script, notes.to_str().unwrap()]
                .map(OsString::from)
                .into(),
            ..Computer::default()
        };
        assert!(computer.view(&folder).unwrap().is_none());
        let refused = computer.run_task(ComputerTask::Restart).unwrap_err();
        assert_eq!(refused.kind(), ErrorKind::NotFound);
        assert!(!notes.exists());

        let state = r#"{"version": "0.1.7", "next": "0.1.8", "before": null}"#;
        std::fs::write(&computer.state, state).unwrap();
        std::fs::write(folder.join("update-percent"), "42\n").unwrap();
        let view = computer.view(&folder).unwrap().unwrap();
        assert_eq!(view.update_percent, Some(42));
        assert_eq!(view.next.as_deref(), Some("0.1.8"));
        assert!(view.is_updating && !view.update_failed && view.before.is_none());
        computer.run_task(ComputerTask::GoBack).unwrap();
        let refused = computer.run_task(ComputerTask::TurnOff).unwrap_err();
        assert_eq!(refused.to_string(), "no");
        let noted = std::fs::read_to_string(&notes).unwrap();
        let asked: Vec<_> = noted.lines().skip(1).collect();
        assert_eq!(
            asked,
            ["start --no-block media-center-go-back.service", "poweroff"]
        );
        let _ = std::fs::remove_dir_all(&folder);
    }
}
