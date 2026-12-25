use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use super::ProjectType;
use super::blood_manifest::{self, Text};
use crate::error::{Error, Result};

const PACKAGE_FILE: &str = "package.blood";
const WORKSPACE_FILE: &str = "workspace.blood";

/// Projects in the Blood programming language (blood-lang.org).
///
/// The version is the `version` of `Package { ... }` in `package.blood`. In a
/// workspace, every member with a version is released under the same tag and so
/// has the same version; a member without one, such as a test or an example, is
/// left alone. A member with a `vership.toml` of its own is an independent
/// project, released under its own tags.
///
/// Blood has no package registry: others add a package by its Git tag, so pushing
/// the tag is the release.
pub struct BloodProject {
    modified_files: RefCell<Vec<PathBuf>>,
}

/// A manifest that carries the version of the release.
struct Versioned {
    /// Relative to the project root.
    path: PathBuf,
    content: String,
    name: Option<String>,
    version: Text,
}

impl BloodProject {
    pub fn new() -> Self {
        Self {
            modified_files: RefCell::new(Vec::new()),
        }
    }
}

impl Default for BloodProject {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether `root` holds a Blood package or workspace.
pub(super) fn has_manifest(root: &Path) -> bool {
    root.join(PACKAGE_FILE).exists() || root.join(WORKSPACE_FILE).exists()
}

/// Whether the Blood manifests at `root` are readable and none has a version to
/// release. A manifest that cannot be read does not count, so that `read_version`
/// gets to report what is wrong with it.
pub(super) fn has_no_version(root: &Path) -> bool {
    versioned(root).is_ok_and(|packages| packages.is_empty())
}

fn read(root: &Path, path: &Path) -> Result<String> {
    std::fs::read_to_string(root.join(path))
        .map_err(|e| Error::Other(format!("read {}: {e}", path.display())))
}

/// The directories of the project's packages, relative to `root` and in order.
/// The root itself is the empty path.
fn package_dirs(root: &Path) -> Result<BTreeSet<PathBuf>> {
    if !root.join(WORKSPACE_FILE).exists() {
        return Ok(BTreeSet::from([PathBuf::new()]));
    }
    let content = read(root, Path::new(WORKSPACE_FILE))?;
    let mut dirs = BTreeSet::new();
    for member in blood_manifest::members(WORKSPACE_FILE, &content)? {
        let refused = || {
            Error::Other(format!(
                "{WORKSPACE_FILE}: member `{member}` is not a directory in the workspace"
            ))
        };
        let mut dir = PathBuf::new();
        for component in Path::new(&member).components() {
            match component {
                Component::CurDir => {}
                Component::Normal(part) => dir.push(part),
                _ => return Err(refused()),
            }
        }
        // Only a whole last part can be a pattern: `*` is one level, `**` all.
        // Any other star names a directory that does not exist.
        let pattern = dir.file_name().and_then(|name| name.to_str());
        let levels = match pattern {
            Some("*") => Some(false),
            Some("**") => Some(true),
            _ => None,
        };
        if levels.is_some() {
            dir.pop();
        }
        if !root.join(&dir).is_dir() {
            return Err(refused());
        }
        match levels {
            Some(all) => collect_packages(root, &dir, all, &mut dirs)?,
            None => {
                dirs.insert(dir);
            }
        }
    }
    Ok(dirs)
}

/// Add the directories below `dir` that hold a package, skipping hidden ones and
/// links as the compiler does.
fn collect_packages(
    root: &Path,
    dir: &Path,
    all_levels: bool,
    dirs: &mut BTreeSet<PathBuf>,
) -> Result<()> {
    let failed =
        |e: std::io::Error| Error::Other(format!("read {}: {e}", root.join(dir).display()));
    for entry in std::fs::read_dir(root.join(dir)).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let hidden = entry.file_name().to_string_lossy().starts_with('.');
        if hidden || !entry.file_type().map_err(failed)?.is_dir() {
            continue;
        }
        let child = dir.join(entry.file_name());
        if root.join(&child).join(PACKAGE_FILE).exists() {
            dirs.insert(child.clone());
        }
        if all_levels {
            collect_packages(root, &child, all_levels, dirs)?;
        }
    }
    Ok(())
}

/// The packages of the project that have a version, in path order.
fn versioned(root: &Path) -> Result<Vec<Versioned>> {
    let mut packages = Vec::new();
    for dir in package_dirs(root)? {
        let independent =
            !dir.as_os_str().is_empty() && root.join(&dir).join("vership.toml").exists();
        if independent {
            continue;
        }
        let path = dir.join(PACKAGE_FILE);
        let content = read(root, &path)?;
        let package = blood_manifest::package(&path.display().to_string(), &content)?;
        if let Some(version) = package.version {
            packages.push(Versioned {
                path,
                content,
                name: package.name,
                version,
            });
        }
    }
    Ok(packages)
}

/// The version of the release and the packages that carry it.
fn release(root: &Path) -> Result<(semver::Version, Vec<Versioned>)> {
    let packages = versioned(root)?;
    let mut version = None;
    for package in &packages {
        let raw = &package.version.value;
        let parsed = semver::Version::parse(raw).map_err(|e| {
            Error::Version(format!(
                "invalid version '{raw}' in {}: {e}",
                package.path.display()
            ))
        })?;
        if version.get_or_insert_with(|| parsed.clone()) != &parsed {
            let found: Vec<String> = packages
                .iter()
                .map(|p| format!("{} {}", p.path.display(), p.version.value))
                .collect();
            return Err(Error::Version(format!(
                "the packages have different versions ({}), but one tag releases them all: give them the same version, or register one that is released separately under [projects] in vership.toml",
                found.join(", ")
            )));
        }
    }
    match version {
        Some(version) => Ok((version, packages)),
        None => Err(Error::Version(format!(
            "no version in any {PACKAGE_FILE}: add `version: \"0.1.0\"` to the packages to release"
        ))),
    }
}

/// Run `blood` with `args`, for the whole workspace.
fn run_blood(root: &Path, args: &[&str], hint: &str) -> Result<()> {
    let name = format!("blood {}", args.join(" "));
    let mut command = std::process::Command::new("blood");
    command.args(args).current_dir(root);
    let status = crate::process::status_with_stdout_to_stderr(&mut command)
        .map_err(|e| Error::Other(format!("run {name}: {e}")))?;
    if status.success() {
        Ok(())
    } else {
        Err(Error::CheckFailed(format!("{name} failed{hint}")))
    }
}

impl ProjectType for BloodProject {
    fn name(&self) -> &str {
        "Blood"
    }

    fn read_version(&self, root: &Path) -> Result<semver::Version> {
        release(root).map(|(version, _)| version)
    }

    fn write_version(&self, root: &Path, new_version: &semver::Version) -> Result<()> {
        let mut modified = self.modified_files.borrow_mut();
        modified.clear();

        for package in release(root)?.1 {
            let mut content = package.content;
            content.replace_range(package.version.span, &new_version.to_string());
            std::fs::write(root.join(&package.path), content)
                .map_err(|e| Error::Other(format!("write {}: {e}", package.path.display())))?;
            modified.push(package.path);
        }
        Ok(())
    }

    fn verify_lockfile(&self, root: &Path) -> Result<()> {
        // `package.lock` records external packages only, so a project without any
        // has none.
        for dir in package_dirs(root)? {
            let path = dir.join(PACKAGE_FILE);
            let content = read(root, &path)?;
            if blood_manifest::package(&path.display().to_string(), &content)?.external {
                // Compares the lock with the manifests and never writes it.
                return run_blood(
                    root,
                    &["pkg", "fetch"],
                    ". Run `blood pkg lock` to update package.lock.",
                );
            }
        }
        Ok(())
    }

    fn sync_lockfile(&self, _root: &Path) -> Result<()> {
        // The project's own version is not in `package.lock`.
        Ok(())
    }

    fn run_lint(&self, root: &Path) -> Result<()> {
        run_blood(root, &["check"], "")?;
        run_blood(root, &["lint"], "")
    }

    fn run_tests(&self, root: &Path) -> Result<()> {
        // The compiler refuses a run without tests, with the same exit code as
        // tests that do not compile.
        run_blood(
            root,
            &["test"],
            ". If the project has no tests, set `tests = false` under [checks] in vership.toml.",
        )
    }

    fn release_files(&self, root: &Path) -> Result<Vec<PathBuf>> {
        Ok(versioned(root)?.into_iter().map(|p| p.path).collect())
    }

    fn modified_files(&self) -> Vec<PathBuf> {
        self.modified_files.borrow().clone()
    }

    fn publishes_only_git_tag(&self) -> bool {
        true
    }

    /// The package at the root, or the only one released.
    fn package_name(&self, root: &Path) -> Result<Option<String>> {
        let mut packages = versioned(root)?;
        let at = packages
            .iter()
            .position(|p| p.path == Path::new(PACKAGE_FILE));
        Ok(match (at, packages.len()) {
            (Some(at), _) => packages.swap_remove(at).name,
            (None, 1) => packages.remove(0).name,
            _ => None,
        })
    }
}
