//! The only file names that a package may hold. Everything else is refused, so no name can lead out
//! of the package or mean something else on another system.

use domain::Id;

use crate::{Kind, PackageError};

const PICTURES: [&str; 4] = ["jpeg", "jpg", "png", "webp"];
/// Windows opens a device for these, whatever the extension is.
const DEVICES: [&str; 6] = ["aux", "con", "nul", "prn", "com", "lpt"];

/// Checks the path of a document or picture inside a package.
pub(crate) fn check(kind: Kind, path: &str) -> Result<(), PackageError> {
    if path == kind.document() {
        return Ok(());
    }
    let picture = path
        .strip_prefix("assets/")
        .and_then(|name| name.split_once('.'));
    match picture {
        Some((id, extension))
            if PICTURES.contains(&extension) && Id::try_from(id).is_ok() && !is_device(id) =>
        {
            Ok(())
        }
        _ => Err(PackageError::refused(
            path,
            "Packages can't hold a file with this name.",
        )),
    }
}

fn is_device(id: &str) -> bool {
    let name = id.trim_end_matches(|c: char| c.is_ascii_digit());
    match id.len() - name.len() {
        0 => DEVICES[..4].contains(&name),
        1 => DEVICES[4..].contains(&name),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_documents_and_pictures_are_allowed() {
        for good in ["theme.json", "assets/box-art.png", "assets/com10.webp"] {
            assert!(check(Kind::Theme, good).is_ok(), "{good}");
        }
        for bad in [
            "history.json",
            "manifest.json",
            "/theme.json",
            "../theme.json",
            "assets/../theme.json",
            "assets\\box.png",
            "assets/Box.png",
            "assets/box.PNG",
            "assets/box.png/",
            "assets/box.tar.png",
            "assets/more/box.png",
            "assets/box.zip",
            "assets/run.gd",
            "assets/con.png",
            "assets/com1.png",
            "C:box.png",
        ] {
            assert!(check(Kind::Theme, bad).is_err(), "{bad}");
        }
    }
}
