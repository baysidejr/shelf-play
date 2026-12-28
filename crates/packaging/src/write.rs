use std::fs::File;
use std::io::{BufReader, Read, Seek, Write};
use std::path::{Path, PathBuf};

use imagesize::ImageType;
use serde_json::Value;
use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, System, ZipWriter};

use crate::manifest::{Entry, Kind, MANIFEST, Manifest, required_capabilities};
use crate::{PackageError, names};

/// Also the limit for the manifest.
pub(crate) const MAX_DOCUMENT_BYTES: usize = 1024 * 1024;
const MAX_PIXELS: usize = 16 * 1024 * 1024;

/// A picture to pack.
pub struct Asset {
    /// The file's name in the package: its ID and extension.
    pub name: String,
    pub path: PathBuf,
}

/// Packs a document that has already been validated. `target` is only complete if this succeeds.
pub fn write(
    kind: Kind,
    id: &str,
    version: u32,
    document: &Value,
    assets: &[Asset],
    target: impl Write + Seek,
) -> Result<Manifest, PackageError> {
    let schema_version = document["schemaVersion"]
        .as_u64()
        .and_then(|version| u32::try_from(version).ok())
        .ok_or_else(|| PackageError::refused(kind.document(), "It has no schemaVersion."))?;
    let text = document.to_string().into_bytes();
    if text.len() > MAX_DOCUMENT_BYTES {
        return Err(PackageError::refused(
            kind.document(),
            "It is larger than 1 MiB.",
        ));
    }

    let mut files = vec![(
        Entry {
            path: kind.document().into(),
            bytes: text.len() as u64,
            sha256: hex(&Sha256::digest(&text)),
        },
        None,
    )];
    for asset in assets {
        let entry = entry(asset)?;
        names::check(kind, &entry.path)?;
        check_picture(&entry.path, &asset.path)?;
        files.push((entry, Some(asset)));
    }
    files.sort_by(|(a, _), (b, _)| a.path.cmp(&b.path));
    let manifest = Manifest {
        kind,
        package_id: id.into(),
        package_version: version,
        schema_version,
        exporter: concat!("shelf-play ", env!("CARGO_PKG_VERSION")).into(),
        min_runtime: env!("CARGO_PKG_VERSION").into(),
        required_capabilities: required_capabilities(kind, document),
        document: kind.document().into(),
        files: files.iter().map(|(entry, _)| entry.clone()).collect(),
    };
    check_size(kind, &manifest.files)?;
    let listing = serde_json::to_vec_pretty(&manifest).map_err(std::io::Error::from)?;
    if listing.len() > MAX_DOCUMENT_BYTES {
        return Err(PackageError::refused(MANIFEST, "It is larger than 1 MiB."));
    }

    // Everything that a ZIP file records about its origin is fixed.
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .last_modified_time(DateTime::default())
        .system(System::Unix)
        .unix_permissions(0o644);
    let mut archive = ZipWriter::new(target);
    archive.start_file(MANIFEST, options)?;
    archive.write_all(&listing)?;
    for (entry, asset) in &files {
        archive.start_file(entry.path.as_str(), options)?;
        match asset {
            None => archive.write_all(&text)?,
            Some(asset) => {
                let copied = copy(File::open(&asset.path)?, &mut archive)?;
                if copied != (entry.bytes, entry.sha256.clone()) {
                    let reason = "It changed during the export. Export again.";
                    return Err(PackageError::refused(&entry.path, reason));
                }
            }
        }
    }
    archive.finish()?.flush()?;
    Ok(manifest)
}

/// Whether a file is a picture that the apps can show, and of the type that its name says.
pub fn is_picture(path: &Path) -> bool {
    check_picture(&path.to_string_lossy(), path).is_ok()
}

/// `name` is only for its extension and for messages.
pub(crate) fn check_picture(name: &str, path: &Path) -> Result<(), PackageError> {
    let expected = match name.rsplit_once('.') {
        Some((_, "png")) => ImageType::Png,
        Some((_, "jpg" | "jpeg")) => ImageType::Jpeg,
        Some((_, "webp")) => ImageType::Webp,
        _ => {
            let reason = "Only PNG, JPEG and WebP pictures can be packed.";
            return Err(PackageError::refused(name, reason));
        }
    };
    let mut reader = BufReader::new(File::open(path)?);
    if imagesize::reader_type(&mut reader).ok() != Some(expected) {
        let reason = "Its content is not the type of picture that its name says.";
        return Err(PackageError::refused(name, reason));
    }
    reader.rewind()?;
    let size = imagesize::reader_size(reader)
        .map_err(|_| PackageError::refused(name, "It is damaged."))?;
    if size.width == 0 || size.height == 0 || size.width.saturating_mul(size.height) > MAX_PIXELS {
        let reason = "Pictures can have up to 16 megapixels.";
        return Err(PackageError::refused(name, reason));
    }
    Ok(())
}

pub(crate) fn check_size(kind: Kind, files: &[Entry]) -> Result<(), PackageError> {
    // The manifest is a file too.
    let (mut count, mut total) = (1, 0_u64);
    for file in files {
        count += 1;
        total = total.saturating_add(file.bytes);
        if file.bytes > kind.max_file_bytes() {
            return Err(PackageError::refused(&file.path, "It is too large."));
        }
    }
    if count > kind.max_files() {
        let reason = format!("It can hold up to {} files.", kind.max_files());
        return Err(PackageError::refused("package", reason));
    }
    if total > kind.max_total_bytes() {
        let limit = kind.max_total_bytes() / 1024 / 1024;
        let reason = format!("It can hold up to {limit} MiB.");
        return Err(PackageError::refused("package", reason));
    }
    Ok(())
}

fn entry(asset: &Asset) -> Result<Entry, PackageError> {
    let (bytes, sha256) = copy(File::open(&asset.path)?, &mut std::io::sink())?;
    Ok(Entry {
        path: format!("assets/{}", asset.name),
        bytes,
        sha256,
    })
}

/// The SHA-256 of a whole file, such as a finished package.
pub fn digest(file: impl Read) -> std::io::Result<String> {
    Ok(copy(file, &mut std::io::sink())?.1)
}

/// Returns the length and SHA-256 of what was copied.
pub(crate) fn copy(mut from: impl Read, to: &mut impl Write) -> std::io::Result<(u64, String)> {
    let mut hash = Sha256::new();
    let mut length = 0;
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let read = from.read(&mut buffer)?;
        if read == 0 {
            return Ok((length, hex(&hash.finalize())));
        }
        hash.update(&buffer[..read]);
        to.write_all(&buffer[..read])?;
        length += read as u64;
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn json(path: &str) -> Value {
        serde_json::from_str(&std::fs::read_to_string(root().join(path)).unwrap()).unwrap()
    }

    fn art(name: &str, file: &str) -> Asset {
        Asset {
            name: name.into(),
            path: root().join("fixtures/art").join(file),
        }
    }

    fn pack(assets: &[Asset]) -> Result<(Manifest, Vec<u8>), PackageError> {
        let theme = json("themes/stadia.theme.json");
        let mut target = Cursor::new(Vec::new());
        let manifest = write(Kind::Theme, "stadia", 7, &theme, assets, &mut target)?;
        Ok((manifest, target.into_inner()))
    }

    #[test]
    fn the_same_content_gives_the_same_bytes() {
        let orbit = || art("orbit.webp", "orbit-art.webp");
        let lantern = || art("lantern.webp", "lantern-art.webp");
        let (manifest, first) = pack(&[orbit(), lantern()]).unwrap();
        let (_, second) = pack(&[lantern(), orbit()]).unwrap();
        assert!(first == second);
        let paths: Vec<_> = manifest.files.iter().map(|file| &file.path).collect();
        assert_eq!(
            paths,
            ["assets/lantern.webp", "assets/orbit.webp", "theme.json"]
        );
        assert_eq!(manifest.package_version, 7);
        for needed in [
            "actions.launch_selection",
            "components.gallery",
            "navigation.home",
        ] {
            let needs = &manifest.required_capabilities;
            assert!(needs.iter().any(|name| name == needed), "{needed}");
        }
    }

    /// Where a package was made never shows. These are the only parts that could tell.
    #[test]
    fn nothing_in_the_archive_depends_on_the_system() {
        let (manifest, bytes) = pack(&[art("orbit.webp", "orbit-art.webp")]).unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        assert_eq!(archive.len(), manifest.files.len() + 1);
        for index in 0..archive.len() {
            let file = archive.by_index(index).unwrap();
            assert_eq!(file.compression(), CompressionMethod::Stored);
            assert_eq!(file.last_modified(), Some(DateTime::default()));
            assert_eq!(file.unix_mode(), Some(0o100_644));
        }
        let listing: Manifest =
            serde_json::from_reader(archive.by_name(MANIFEST).unwrap()).unwrap();
        assert_eq!(listing, manifest);
    }

    #[test]
    fn everything_a_theme_needs_is_a_published_capability() {
        let (manifest, _) = pack(&[]).unwrap();
        let published = json("schemas/capabilities.json");
        for need in manifest.required_capabilities {
            let (list, name) = need.split_once('.').unwrap();
            let known = published[list].as_array().unwrap();
            assert!(known.iter().any(|entry| entry == name), "{need}");
        }
    }

    #[test]
    fn refuses_files_that_are_not_what_they_say() {
        for (name, file) in [
            ("orbit.png", "orbit-art.webp"),
            ("orbit.exe", "orbit-art.webp"),
            ("stadia.png", "../../themes/stadia.theme.json"),
        ] {
            let result = pack(&[art(name, file)]);
            assert!(
                matches!(result, Err(PackageError::Refused { file, .. }) if file == format!("assets/{name}")),
                "{name}"
            );
        }
    }
}
