//! `media-center-setup` lies in the folder of a finished build. Without arguments it installs that build
//! for the signed-in user, or upgrades to it.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use library::Library;
use setup::{Result, Setup, SetupError, System, Version};

const USAGE: &str = "Usage: media-center-setup [--programs <folder>] [--data <folder>] [<what>]

Without <what>, this installs the build in its own folder, or upgrades to it.
  --install          Do that without waiting for a key at the end
  --back             Go back to the version before, with the library from then if it has to
  --at-sign-in       Start the background service with the computer, for tags and the green button
  --not-at-sign-in   Don't
  --tv-at-sign-in    Open the TV app with the computer
  --no-tv-at-sign-in Don't
  --remove           Remove the programs, and keep the library, themes and settings";

enum What {
    Install,
    Back,
    AtSignIn(bool),
    TvAtSignIn(bool),
    Remove,
    /// Asked by a newer version that is being left.
    Restore(PathBuf),
    /// Asked by the Media Center system before it opens the TV app.
    FitLibrary,
}

struct Asked {
    programs: Option<PathBuf>,
    data: Option<PathBuf>,
    what: What,
}

fn read(mut arguments: impl Iterator<Item = OsString>) -> Option<Asked> {
    let mut asked = Asked {
        programs: None,
        data: None,
        what: What::Install,
    };
    while let Some(argument) = arguments.next() {
        match argument.to_str()? {
            "--programs" => asked.programs = Some(arguments.next()?.into()),
            "--data" => asked.data = Some(arguments.next()?.into()),
            "--install" => asked.what = What::Install,
            "--back" => asked.what = What::Back,
            "--at-sign-in" => asked.what = What::AtSignIn(true),
            "--not-at-sign-in" => asked.what = What::AtSignIn(false),
            "--tv-at-sign-in" => asked.what = What::TvAtSignIn(true),
            "--no-tv-at-sign-in" => asked.what = What::TvAtSignIn(false),
            "--remove" => asked.what = What::Remove,
            "--restore" => asked.what = What::Restore(arguments.next()?.into()),
            "--fit-library" => asked.what = What::FitLibrary,
            _ => return None,
        }
    }
    Some(asked)
}

#[tokio::main]
async fn main() -> ExitCode {
    // Somebody who opened this from a folder would not see what it says before the window closes.
    let is_opened_by_hand = std::env::args_os().len() == 1;
    let result = match read(std::env::args_os().skip(1)) {
        Some(asked) => work(asked).await,
        None => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let code = match result {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    };
    if cfg!(windows) && is_opened_by_hand {
        println!("Press Enter to close this window.");
        let _ = std::io::stdin().read_line(&mut String::new());
    }
    code
}

async fn work(asked: Asked) -> Result<String> {
    let no_home = || std::io::Error::other("this user has no folder for programs");
    let data = asked.data.or_else(media_core::usual_data);
    let data = data.ok_or_else(no_home)?;
    if let What::Restore(copy) = asked.what {
        Library::restore(&data, &copy).await?;
        return Ok("The library is back.".into());
    }
    if let What::FitLibrary = asked.what {
        let text = match setup::fit_library(&data).await? {
            true => "The library is the one from before the upgrade again.",
            false => "The library fits.",
        };
        return Ok(text.into());
    }
    let setup = Setup {
        programs: asked.programs.or_else(usual_programs).ok_or_else(no_home)?,
        data,
        shortcuts: System,
    };
    Ok(match asked.what {
        What::Back => {
            let folder = setup.go_back().await?;
            format!(
                "Media Center is the one from before again, in {}.",
                folder.display()
            )
        }
        What::AtSignIn(on) => {
            setup.at_sign_in(on)?;
            let does = if on { "starts" } else { "doesn't start" };
            format!("The background service {does} with the computer from now on.")
        }
        What::TvAtSignIn(on) => {
            setup.tv_at_sign_in(on)?;
            let does = if on { "opens" } else { "doesn't open" };
            format!("Media Center {does} with the computer from now on.")
        }
        What::Remove => {
            setup.remove().await?;
            format!(
                "Media Center is removed. Your library is still in {}.",
                setup.data.display()
            )
        }
        What::Install | What::Restore(_) | What::FitLibrary => {
            let program = std::env::current_exe()?;
            let from = program.parent().ok_or(SetupError::Incomplete)?;
            let folder = setup.install(from, &Version::this()).await?;
            format!(
                "Media Center is installed in {}.\nOpen it from the start menu.",
                folder.display()
            )
        }
    })
}

fn usual_programs() -> Option<PathBuf> {
    let folder = |name: &str| std::env::var_os(name).map(PathBuf::from);
    if cfg!(windows) {
        return Some(folder("LOCALAPPDATA")?.join("Programs/Media Center"));
    }
    Some(folder("HOME")?.join(".local/opt/media-center"))
}
