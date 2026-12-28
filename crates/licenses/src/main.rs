//! Writes the licenses of every Rust library inside the finished programs, which a package has to bring
//! along. `cargo run -p licenses -- <file>` reads them from the sources that Cargo downloaded.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// `tools/package.sh` puts these into a package.
const PROGRAMS: [&str; 6] = [
    "media-core",
    "store-window",
    "studio-core",
    "theme-mcp",
    "setup",
    "measure",
];
const NAMES: [&str; 6] = [
    "license",
    "licence",
    "copying",
    "notice",
    "copyright",
    "unlicense",
];

/// Some libraries only name the license. The other licenses here need the text of their authors.
const MIT: &str = "\
Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the \"Software\"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
";

fn main() -> Result<()> {
    let target = std::env::args_os().nth(1);
    let target = target.ok_or("usage: licenses <file>")?;
    let host = Command::new("rustc").arg("-vV").output()?;
    let host = String::from_utf8(host.stdout)?;
    let host = host.lines().find_map(|line| line.strip_prefix("host: "));
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--format-version=1", "--locked"])
        .args(["--filter-platform", host.ok_or("rustc names no host")?])
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into());
    }
    let metadata = serde_json::from_slice(&output.stdout)?;
    fs::write(target, collect(&metadata)?)?;
    Ok(())
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map(Vec::as_slice).unwrap_or_default()
}

fn collect(metadata: &Value) -> Result<String> {
    // The libraries that share a text come together.
    let mut texts: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for package in shipped(metadata) {
        let name = format!("{} {}", text(package, "name"), text(package, "version"));
        let folder = Path::new(text(package, "manifest_path")).parent();
        let mut files = Vec::new();
        find(folder.ok_or("a package has no folder")?, &mut files)?;
        if files.is_empty() {
            if !text(package, "license").contains("MIT") {
                return Err(format!("{name} brings no license text").into());
            }
            let authors: Vec<_> = list(package, "authors")
                .iter()
                .filter_map(Value::as_str)
                .collect();
            let owner = if authors.is_empty() {
                format!("the authors of {}", text(package, "name"))
            } else {
                authors.join(", ")
            };
            let own = format!("MIT License\n\nCopyright (c) {owner}\n\n{MIT}");
            texts.entry(own).or_default().insert(name.clone());
        }
        for file in files {
            let license = String::from_utf8_lossy(&fs::read(file)?).replace("\r\n", "\n");
            texts.entry(license).or_default().insert(name.clone());
        }
    }
    let mut all = String::from("The Rust libraries inside Media Center and their licenses\n");
    for (license, names) in texts {
        let names: Vec<_> = names.into_iter().collect();
        let line = "=".repeat(80);
        write!(all, "\n{line}\n{}\n{line}\n\n", names.join(", "))?;
        all.push_str(license.trim_end());
        all.push('\n');
    }
    Ok(all)
}

/// The libraries that become a part of the programs. Tests and build scripts can use others.
fn shipped(metadata: &Value) -> Vec<&Value> {
    let packages = list(metadata, "packages").iter();
    let packages: BTreeMap<_, _> = packages.map(|one| (text(one, "id"), one)).collect();
    let nodes = list(&metadata["resolve"], "nodes").iter();
    let nodes: BTreeMap<_, _> = nodes.map(|one| (text(one, "id"), one)).collect();
    let is_ours = |package: &Value| package["source"].is_null();
    let mut open: Vec<&str> = packages
        .iter()
        .filter(|(_, one)| is_ours(one) && PROGRAMS.contains(&text(one, "name")))
        .map(|(id, _)| *id)
        .collect();
    let mut seen = BTreeSet::new();
    while let Some(id) = open.pop() {
        if seen.insert(id) {
            let used = list(nodes[id], "deps").iter().filter(|used| {
                let mut kinds = list(used, "dep_kinds").iter();
                kinds.any(|kind| kind["kind"].is_null())
            });
            open.extend(used.map(|used| text(used, "pkg")));
        }
    }
    let seen = seen.into_iter().map(|id| packages[id]);
    seen.filter(|package| !is_ours(package)).collect()
}

/// Libraries in other languages lie in folders of their own, with their own licenses.
fn find(folder: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if entry.file_type()?.is_dir() {
            find(&entry.path(), files)?;
        } else if NAMES.iter().any(|start| name.starts_with(start))
            && !name.ends_with(".rs")
            && !name.ends_with(".html")
        {
            files.push(entry.path());
        }
    }
    files.sort();
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_what_is_shipped_counts() {
        let package =
            |id: &str, source: Option<&str>| json!({"id": id, "name": id, "source": source});
        let uses = |id: &str, kind: Option<&str>| json!({"pkg": id, "dep_kinds": [{"kind": kind}]});
        let metadata = json!({
            "packages": [package("setup", None), package("library", None),
                package("sqlx", Some("registry")), package("cc", Some("registry")),
                package("tempfile", Some("registry"))],
            "resolve": {"nodes": [
                {"id": "setup", "deps": [uses("library", None), uses("tempfile", Some("dev"))]},
                {"id": "library", "deps": [uses("sqlx", None)]},
                {"id": "sqlx", "deps": [uses("cc", Some("build"))]},
                {"id": "cc", "deps": []},
                {"id": "tempfile", "deps": []},
            ]},
        });
        let names: Vec<_> = shipped(&metadata)
            .into_iter()
            .map(|one| text(one, "name"))
            .collect();
        assert_eq!(names, ["sqlx"]);
    }
}
