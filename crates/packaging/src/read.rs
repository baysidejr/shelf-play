use std::collections::BTreeSet;
use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::Path;
use std::sync::LazyLock;

use domain::Id;
use serde_json::Value;
use zip::{CompressionMethod, ZipArchive};

use crate::manifest::{MANIFEST, Manifest, required_capabilities};
use crate::write::{MAX_DOCUMENT_BYTES, check_picture, check_size, copy};
use crate::{Kind, PackageError, names};

/// The document format that this version reads.
const SCHEMA_VERSION: u32 = 1;

static CAPABILITIES: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../schemas/capabilities.json"))
        .expect("the bundled capabilities are JSON")
});

/// A package that was unpacked and checked.
#[derive(Debug)]
pub struct Unpacked {
    pub manifest: Manifest,
    pub document: Value,
}

/// Checks a package from anywhere, and unpacks it into `target`, an empty directory. After a
/// refusal the directory can hold some files. The caller still has to validate the document.
pub fn unpack(kind: Kind, package: &Path, target: &Path) -> Result<Unpacked, PackageError> {
    let whole = |reason: &str| PackageError::refused("package", reason);
    let file = File::open(package)?;
    if file.metadata()?.len() > kind.max_package_bytes() {
        return Err(whole("It is too large."));
    }
    let mut archive = ZipArchive::new(BufReader::new(file))?;
    if archive.len() > kind.max_files() {
        return Err(whole("It holds too many files."));
    }
    // Finds duplicate names, entries that share data, and records that contradict each other.
    archive.validate_header_consistency()?;

    let mut listing = Vec::new();
    extract(
        &mut archive,
        MANIFEST,
        MAX_DOCUMENT_BYTES as u64,
        &mut listing,
    )?;
    let manifest: Manifest = serde_json::from_slice(&listing)
        .map_err(|error| PackageError::refused(MANIFEST, error.to_string()))?;
    check_manifest(kind, &manifest)?;
    // Each listed file is found by name below. With equal counts, there can be no unlisted one.
    if archive.len() != manifest.files.len() + 1 {
        return Err(whole("It holds a file that its manifest doesn't list."));
    }

    std::fs::create_dir_all(target.join("assets"))?;
    for entry in &manifest.files {
        let path = target.join(&entry.path);
        let mut file = File::options().write(true).create_new(true).open(&path)?;
        let found = extract(&mut archive, &entry.path, entry.bytes, &mut file)?;
        file.sync_all()?;
        if found != (entry.bytes, entry.sha256.clone()) {
            let reason = "It doesn't match the manifest.";
            return Err(PackageError::refused(&entry.path, reason));
        }
        if entry.path != manifest.document {
            check_picture(&entry.path, &path)?;
        }
    }
    std::fs::write(target.join(MANIFEST), listing)?;

    let text = std::fs::read(target.join(&manifest.document))?;
    let document: Value = serde_json::from_slice(&text)
        .map_err(|error| PackageError::refused(&manifest.document, error.to_string()))?;
    if document["schemaVersion"] != manifest.schema_version
        || required_capabilities(kind, &document) != manifest.required_capabilities
    {
        let reason = "It doesn't describe the document that it comes with.";
        return Err(PackageError::refused(MANIFEST, reason));
    }
    Ok(Unpacked { manifest, document })
}

/// Copies one plain, uncompressed file of up to `limit` bytes. Returns its length and SHA-256.
fn extract(
    archive: &mut ZipArchive<BufReader<File>>,
    name: &str,
    limit: u64,
    target: &mut impl Write,
) -> Result<(u64, String), PackageError> {
    let file = archive
        .by_name(name)
        .map_err(|_| PackageError::refused(name, "It is missing or can't be read."))?;
    let refusal = if !file.is_file() || file.is_symlink() {
        Some("It is not a plain file.")
    } else if file.encrypted() || file.compression() != CompressionMethod::Stored {
        Some("Packages are not compressed or encrypted. Export it from Theme Studio again.")
    } else if file.size() > limit {
        Some("It is larger than it should be.")
    } else {
        None
    };
    if let Some(reason) = refusal {
        return Err(PackageError::refused(name, reason));
    }
    Ok(copy(file.take(limit), target)?)
}

fn check_manifest(kind: Kind, manifest: &Manifest) -> Result<(), PackageError> {
    let refuse = |reason: String| Err(PackageError::refused(MANIFEST, reason));
    if manifest.kind != kind || manifest.document != kind.document() {
        return refuse("This is a different kind of package.".into());
    }
    if Id::try_from(manifest.package_id.as_str()).is_err() {
        return refuse("The packageId is not a valid ID.".into());
    }
    if let Some(reason) = manifest.unsupported() {
        return refuse(reason);
    }
    if !manifest.files.is_sorted_by(|a, b| a.path < b.path) {
        return refuse("The files are not in order, or one is listed twice.".into());
    }
    for entry in &manifest.files {
        names::check(kind, &entry.path)?;
    }
    let document = manifest
        .files
        .iter()
        .find(|entry| entry.path == manifest.document);
    match document {
        Some(entry) if entry.bytes <= MAX_DOCUMENT_BYTES as u64 => {}
        Some(_) => return refuse("The document is larger than 1 MiB.".into()),
        None => return refuse("The document is not listed.".into()),
    }
    check_size(kind, &manifest.files)
}

impl Manifest {
    /// Why this version of the player can't use the package, if it can't.
    pub fn unsupported(&self) -> Option<String> {
        if self.schema_version != SCHEMA_VERSION {
            return Some(format!(
                "It uses format {}, and this version reads format {SCHEMA_VERSION}.",
                self.schema_version
            ));
        }
        let current = version(env!("CARGO_PKG_VERSION"));
        if version(&self.min_runtime).is_none_or(|needed| Some(needed) > current) {
            return Some(format!("It needs shelf-play {}.", self.min_runtime));
        }
        let known: BTreeSet<_> = ["actions", "bindings", "components", "navigation", "presets"]
            .iter()
            .flat_map(|list| {
                let names = CAPABILITIES[list].as_array().into_iter().flatten();
                names.map(move |name| format!("{list}.{}", name.as_str().unwrap_or_default()))
            })
            .collect();
        let unknown = self
            .required_capabilities
            .iter()
            .find(|name| !known.contains(*name))?;
        Some(format!(
            "It needs {unknown:?}, which this version doesn't have."
        ))
    }
}

fn version(text: &str) -> Option<[u32; 3]> {
    let parts: Result<Vec<u32>, _> = text.split('.').map(str::parse).collect();
    parts.ok()?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::path::PathBuf;

    use serde_json::json;
    use zip::write::SimpleFileOptions;
    use zip::{ZipWriter, write::FileOptions};

    use super::*;
    use crate::Asset;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// The files of a good package, in order.
    fn good() -> Vec<(String, Vec<u8>)> {
        let theme = std::fs::read_to_string(root().join("themes/stadia.theme.json")).unwrap();
        let theme: Value = serde_json::from_str(&theme).unwrap();
        let art = Asset {
            name: "orbit.webp".into(),
            path: root().join("fixtures/art/orbit-art.webp"),
        };
        let mut bytes = Cursor::new(Vec::new());
        crate::write(Kind::Theme, "stadia", 3, &theme, &[art], &mut bytes).unwrap();
        let mut archive = ZipArchive::new(bytes).unwrap();
        (0..archive.len())
            .map(|index| {
                let mut file = archive.by_index(index).unwrap();
                let mut content = Vec::new();
                file.read_to_end(&mut content).unwrap();
                (file.name().unwrap().into_owned(), content)
            })
            .collect()
    }

    fn stored() -> SimpleFileOptions {
        FileOptions::default().compression_method(CompressionMethod::Stored)
    }

    fn archive(files: &[(String, Vec<u8>)]) -> Vec<u8> {
        let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in files {
            archive.start_file(name.as_str(), stored()).unwrap();
            archive.write_all(content).unwrap();
        }
        archive.finish().unwrap().into_inner()
    }

    /// Unpacks into a new directory, and returns the refusal as text.
    fn try_unpack(name: &str, bytes: &[u8]) -> Result<Unpacked, String> {
        let directory =
            std::env::temp_dir().join(format!("shelf-play-unpack-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let package = directory.join("package");
        std::fs::write(&package, bytes).unwrap();
        let result = unpack(Kind::Theme, &package, &directory.join("out"));
        let outside: Vec<_> = std::fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| name != "package" && name != "out")
            .collect();
        std::fs::remove_dir_all(&directory).unwrap();
        assert!(outside.is_empty(), "{outside:?}");
        result.map_err(|error| error.to_string())
    }

    fn with_manifest(edit: impl Fn(&mut Value)) -> Vec<u8> {
        let mut files = good();
        let mut manifest = serde_json::from_slice(&files[0].1).unwrap();
        edit(&mut manifest);
        files[0].1 = manifest.to_string().into_bytes();
        archive(&files)
    }

    #[test]
    fn a_good_package_unpacks() {
        let unpacked = try_unpack("good", &archive(&good())).unwrap();
        assert_eq!(unpacked.manifest.package_version, 3);
        assert_eq!(unpacked.document["id"], "stadia");
    }

    #[test]
    fn refuses_manifests_that_do_not_fit() {
        type Edit = fn(&mut Value);
        let cases: [(&str, Edit, &str); 12] = [
            ("format", |m| m["schemaVersion"] = 2.into(), "uses format 2"),
            (
                "runtime",
                |m| m["minRuntime"] = "9.0.0".into(),
                "needs shelf-play 9",
            ),
            ("kind", |m| m["kind"] = "history".into(), "different kind"),
            ("id", |m| m["packageId"] = "../x".into(), "packageId"),
            ("extra", |m| m["script"] = "run".into(), "unknown field"),
            (
                "hash",
                |m| m["files"][0]["sha256"] = "00".into(),
                "doesn't match",
            ),
            (
                "short",
                |m| m["files"][0]["bytes"] = 9.into(),
                "larger than it should be",
            ),
            (
                "huge",
                |m| m["files"][0]["bytes"] = json!(1_u64 << 40),
                "too large",
            ),
            (
                "path",
                |m| m["files"][0]["path"] = "assets/../up.png".into(),
                "this name",
            ),
            (
                "twice",
                |m| {
                    let first = m["files"][0].clone();
                    m["files"].as_array_mut().unwrap().insert(0, first);
                },
                "listed twice",
            ),
            (
                "unknown",
                |m| m["requiredCapabilities"][0] = "actions.format_disk".into(),
                "format_disk",
            ),
            (
                "hidden",
                |m| m["requiredCapabilities"] = json!([]),
                "doesn't describe",
            ),
        ];
        for (name, edit, expected) in cases {
            let error = try_unpack(name, &with_manifest(edit)).unwrap_err();
            assert!(error.contains(expected), "{name}: {error}");
        }
    }

    #[test]
    fn refuses_archives_with_anything_else_inside() {
        for (index, name) in [
            "../escaped.txt",
            "/escaped.txt",
            "assets/more.zip",
            "THEME.JSON",
        ]
        .into_iter()
        .enumerate()
        {
            let mut files = good();
            files.push((name.into(), b"extra".to_vec()));
            let error = try_unpack(&format!("extra-{index}"), &archive(&files)).unwrap_err();
            assert!(error.contains("doesn't list"), "{name}: {error}");
        }

        let mut files = good();
        files.remove(1);
        let error = try_unpack("missing", &archive(&files)).unwrap_err();
        assert!(
            error.contains("doesn't list") || error.contains("missing"),
            "{error}"
        );
    }

    #[test]
    fn refuses_two_files_with_one_name() {
        let mut files = good();
        // The writer refuses duplicates, so rename one afterwards. Both names are equally long.
        files.push(("theme.jsox".into(), b"{}".to_vec()));
        let mut bytes = archive(&files);
        let (from, to) = (b"theme.jsox", b"theme.json");
        for at in 0..bytes.len() - from.len() {
            if bytes[at..].starts_with(from) {
                bytes[at..at + to.len()].copy_from_slice(to);
            }
        }
        let error = try_unpack("duplicate", &bytes).unwrap_err();
        assert!(error.contains("duplicate"), "{error}");
    }

    #[test]
    fn refuses_links_and_damage() {
        let files = good();
        let mut linked = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in &files {
            if name == "theme.json" {
                linked.add_symlink(name, "/etc/passwd", stored()).unwrap();
            } else {
                linked.start_file(name.as_str(), stored()).unwrap();
                linked.write_all(content).unwrap();
            }
        }
        let linked = linked.finish().unwrap().into_inner();
        let error = try_unpack("link", &linked).unwrap_err();
        assert!(error.contains("not a plain file"), "{error}");

        let whole = archive(&files);
        assert!(try_unpack("cut", &whole[..whole.len() / 2]).is_err());
        assert!(try_unpack("empty", b"").is_err());
        assert!(try_unpack("text", b"not a package").is_err());
        let mut flipped = whole.clone();
        let middle = flipped.len() / 2;
        flipped[middle] ^= 1;
        assert!(try_unpack("flipped", &flipped).is_err());
    }
}
