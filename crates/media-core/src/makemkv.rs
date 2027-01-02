//! Talks to `makemkvcon`, the command line form of MakeMKV, in its robot mode.
//! See <https://www.makemkv.com/developers/usage.txt>.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::Deserialize;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use crate::protected;

/// The number for a disc that does not exist, which only lists the drives.
const NO_DISC: &str = "disc:9999";
const DURATION: u32 = 9;
/// Shorter titles are trailers and menus.
const SHORTEST_SECONDS: &str = "--minlength=600";

const FLATPAK: [&str; 6] = [
    "run",
    "--user",
    "--die-with-parent",
    "--filesystem=host",
    "--command=makemkvcon",
    "com.makemkv.MakeMKV",
];

/// In `backup.json`, for a MakeMKV that is not in the usual place.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MakeMkv {
    program: PathBuf,
    /// Arguments in front of those for MakeMKV, for a program that starts it.
    #[serde(default)]
    arguments: Vec<String>,
}

/// `None` when MakeMKV is not on this computer.
pub fn makemkv(data: &Path) -> std::io::Result<Option<MakeMkv>> {
    let tool: MakeMkv = match std::fs::read(data.join("backup.json")) {
        // The one that our own system got, which lives in Flatpak. It writes to any folder with films.
        Err(error) if error.kind() == ErrorKind::NotFound && protected::has_makemkv(data) => {
            MakeMkv {
                program: "/usr/bin/flatpak".into(),
                arguments: FLATPAK.map(Into::into).into(),
            }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let usual = if cfg!(windows) {
                let folder = std::env::var_os("ProgramFiles(x86)").unwrap_or_default();
                Path::new(&folder).join("MakeMKV/makemkvcon64.exe")
            } else if cfg!(target_os = "macos") {
                "/Applications/MakeMKV.app/Contents/MacOS/makemkvcon".into()
            } else {
                "/usr/bin/makemkvcon".into()
            };
            MakeMkv {
                program: usual,
                arguments: Vec::new(),
            }
        }
        text => serde_json::from_slice(&text?)?,
    };
    Ok(tool.program.is_file().then_some(tool))
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Line {
    /// Its number, whether a disc is in it, and its device.
    Drive(u32, bool, String),
    /// A title, one of its attributes, and the value.
    Title(u32, u32, String),
    /// Of the whole job, from 0 to 100.
    Percent(u8),
    Message(String),
}

fn parse(line: &str) -> Option<Line> {
    let (kind, rest) = line.trim_end().split_once(':')?;
    let fields = fields(rest);
    let number = |index: usize| fields.get(index)?.parse::<u32>().ok();
    match kind {
        "DRV" => {
            const DISC_INSIDE: u32 = 2;
            Some(Line::Drive(
                number(0)?,
                number(1)? == DISC_INSIDE,
                fields.get(6).cloned().unwrap_or_default(),
            ))
        }
        "TINFO" => Some(Line::Title(number(0)?, number(1)?, fields.get(3)?.clone())),
        "PRGV" => {
            let (done, all) = (u64::from(number(1)?), u64::from(number(2)?));
            let percent = (done * 100).checked_div(all)?.min(100);
            Some(Line::Percent(u8::try_from(percent).ok()?))
        }
        "MSG" => Some(Line::Message(fields.get(3)?.clone())),
        _ => None,
    }
}

/// Splits at commas outside quotes. A backslash protects the next character.
fn fields(text: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut quoted = false;
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        let last = fields.last_mut().expect("there is always one");
        match character {
            '\\' => last.extend(characters.next()),
            '"' => quoted = !quoted,
            ',' if !quoted => fields.push(String::new()),
            _ => last.push(character),
        }
    }
    fields
}

fn seconds(duration: &str) -> u64 {
    duration
        .split(':')
        .filter_map(|part| part.parse::<u64>().ok())
        .fold(0, |sum, part| sum * 60 + part)
}

impl MakeMkv {
    /// The number that MakeMKV has for a drive.
    pub async fn drive(&self, device: &str) -> std::io::Result<Option<u32>> {
        let mut found = Vec::new();
        self.run(&["--cache=1", "info", NO_DISC], None, |line| {
            if let Line::Drive(number, true, name) = line {
                found.push((number, name));
            }
        })
        .await?;
        let named = found
            .iter()
            .find(|(_, name)| name.trim_end_matches('\\').eq_ignore_ascii_case(device));
        // Older versions do not name the device.
        let only = || (found.len() == 1 && found[0].1.is_empty()).then(|| &found[0]);
        Ok(named.or_else(only).map(|(number, _)| *number))
    }

    /// The longest title of a disc.
    pub async fn main_title(&self, drive: u32) -> std::io::Result<Option<u32>> {
        let mut longest: Option<(u64, u32)> = None;
        let disc = format!("disc:{drive}");
        self.run(&[SHORTEST_SECONDS, "info", &disc], None, |line| {
            if let Line::Title(title, DURATION, duration) = line {
                let length = seconds(&duration);
                if longest.is_none_or(|(most, _)| length > most) {
                    longest = Some((length, title));
                }
            }
        })
        .await?;
        Ok(longest.map(|(_, title)| title))
    }

    /// Saves a title as a video file, or the whole disc without one. Returns the last message of MakeMKV if it
    /// says that it failed.
    pub async fn save(
        &self,
        drive: u32,
        title: Option<u32>,
        folder: &Path,
        mut progress: impl FnMut(u8),
    ) -> std::io::Result<Result<(), String>> {
        let disc = format!("disc:{drive}");
        let title = title.map(|title| title.to_string());
        let mut arguments = vec!["--progress=-same", "--noscan"];
        match &title {
            Some(title) => arguments.extend([SHORTEST_SECONDS, "mkv", &disc, title]),
            // Without this, a copy keeps the disc's protection, and most players can't open it. All of the
            // work is MakeMKV's, as it is for a single title.
            None => arguments.extend(["backup", "--decrypt", &disc]),
        }
        let mut last = String::new();
        let done = self
            .run(&arguments, Some(folder), |line| match line {
                Line::Percent(percent) => progress(percent),
                Line::Message(text) => last = text,
                _ => {}
            })
            .await?;
        Ok(if done { Ok(()) } else { Err(last) })
    }

    /// Runs MakeMKV and says whether it ended well. It stops when the caller stops waiting.
    async fn run(
        &self,
        arguments: &[&str],
        folder: Option<&Path>,
        mut heard: impl FnMut(Line),
    ) -> std::io::Result<bool> {
        let mut all: Vec<OsString> = self.arguments.iter().map(Into::into).collect();
        all.push("-r".into());
        all.extend(arguments.iter().map(Into::into));
        all.extend(folder.map(Into::into));
        let mut command = Command::new(&self.program);
        command
            .args(all)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000);
        let mut child = command.spawn()?;
        let output = child.stdout.take().ok_or(ErrorKind::BrokenPipe)?;
        let mut lines = BufReader::new(output).split(b'\n');
        while let Some(line) = lines.next_segment().await? {
            if let Some(line) = parse(&String::from_utf8_lossy(&line)) {
                heard(line);
            }
        }
        // It has nothing more to say, so it ends soon.
        let ended = tokio::time::timeout(Duration::from_secs(60), child.wait()).await;
        Ok(ended.map_err(std::io::Error::other)??.success())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn robot_lines_are_understood() {
        let drive = r#"DRV:0,2,999,1,"BD-RE \"HL\", 1.0","HARBOR","E:""#;
        assert_eq!(parse(drive), Some(Line::Drive(0, true, "E:".into())));
        let empty = r#"DRV:1,0,999,0,"DVD","""#;
        assert_eq!(parse(empty), Some(Line::Drive(1, false, String::new())));
        let title = r#"TINFO:3,9,0,"1:52:13""#;
        assert_eq!(parse(title), Some(Line::Title(3, 9, "1:52:13".into())));
        assert_eq!(seconds("1:52:13"), 6733);
        assert_eq!(parse("PRGV:10,32768,65536"), Some(Line::Percent(50)));
        assert_eq!(parse("PRGV:0,0,0"), None);
        let message = r#"MSG:5010,0,0,"Failed to open disc","Failed to open disc""#;
        let expected = Line::Message("Failed to open disc".into());
        assert_eq!(parse(message), Some(expected));
        assert_eq!(parse("running 1 test"), None);
    }
}
