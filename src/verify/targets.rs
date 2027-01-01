use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::config::VerifyConfig;
use crate::error::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Tag,
    Release,
    Crates { name: String },
    Pypi { name: String },
    Npm { name: String },
    Homebrew { tap: String, formulas: Vec<String> },
    Ghcr { image: String },
}

impl Target {
    pub fn name(&self) -> &'static str {
        match self {
            Target::Tag => "tag",
            Target::Release => "release",
            Target::Crates { .. } => "crates",
            Target::Pypi { .. } => "pypi",
            Target::Npm { .. } => "npm",
            Target::Homebrew { .. } => "homebrew",
            Target::Ghcr { .. } => "ghcr",
        }
    }
}

/// What one resolution of a project's targets is for.
///
/// `wanted` names the targets the caller will check. A manifest is read only
/// when a target it decides is wanted, so a malformed `package.json` in a Rust
/// project fails a run that checks npm, and nothing else: a run that skipped
/// npm or narrowed to other targets never asked a question that file answers.
pub(crate) struct Scope<'a> {
    /// The release being resolved; see [`pypi_distributions`].
    pub version: Option<&'a str>,
    /// Roots of independently released projects, never scanned.
    pub excluded: &'a [PathBuf],
    pub wanted: &'a dyn Fn(&str) -> bool,
}

impl Scope<'_> {
    /// Every target wanted: the scope of a run with no filter.
    pub(crate) fn all<'a>(version: Option<&'a str>, excluded: &'a [PathBuf]) -> Scope<'a> {
        Scope {
            version,
            excluded,
            wanted: &|_| true,
        }
    }

    /// Whether this run checks `target`: the caller wants it and
    /// `verify.skip` does not remove it.
    fn wants(&self, config: &VerifyConfig, target: &str) -> bool {
        (self.wanted)(target) && !config.skip.iter().any(|s| s == target)
    }
}

/// The target names a run wants: those `only` lists (all when None), minus
/// `skip` and the configured `verify.skip`. Every name `only` and `skip`
/// give is validated, so a misspelt filter is an error instead of a filter
/// that matches nothing. `verify.skip` is validated where it is a contract,
/// against a declared target list (see [`declared_targets`]).
pub(crate) fn wanted_targets(
    config: &VerifyConfig,
    only: Option<&str>,
    skip: Option<&str>,
) -> Result<Vec<&'static str>> {
    let only = only.map(parse_target_list).transpose()?;
    let skip = skip.map(parse_target_list).transpose()?.unwrap_or_default();
    Ok(TARGET_NAMES
        .into_iter()
        .filter(|name| only.as_ref().is_none_or(|o| o.iter().any(|n| n == name)))
        .filter(|name| !skip.iter().any(|n| n == name))
        .filter(|name| !config.skip.iter().any(|n| n == name))
        .collect())
}

/// Candidate Homebrew formula names to probe, in priority order. A formula is
/// conventionally named after the installed binary (the crate name for a Rust
/// tool), which is not always the repository name — e.g. the `clispec-cli` repo
/// ships a `clispec` formula. An explicit `formula` config wins outright;
/// otherwise try the crate name then the repo name, deduplicated, and use
/// whichever formula actually exists in the tap.
pub(crate) fn formula_candidates(
    config_formula: Option<&str>,
    crate_name: Option<&str>,
    repo: &str,
) -> Vec<String> {
    if let Some(f) = config_formula {
        return vec![f.to_string()];
    }
    let mut out: Vec<String> = Vec::new();
    for name in [crate_name, Some(repo)].into_iter().flatten() {
        if !out.iter().any(|n| n == name) {
            out.push(name.to_string());
        }
    }
    out
}

#[derive(Deserialize)]
struct CargoManifest {
    package: Option<CargoPackage>,
    workspace: Option<CargoWorkspace>,
    bin: Option<Vec<CargoBin>>,
}

#[derive(Deserialize)]
struct CargoPackage {
    name: Option<String>,
    publish: Option<toml::Value>,
    autobins: Option<bool>,
}

#[derive(Deserialize)]
struct CargoWorkspace {
    members: Option<Vec<String>>,
    exclude: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct CargoBin {
    name: Option<String>,
    path: Option<String>,
    #[serde(rename = "required-features")]
    required_features: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct Pyproject {
    project: Option<PyprojectProject>,
    #[serde(rename = "build-system")]
    build_system: Option<toml::Value>,
}

#[derive(Deserialize)]
struct PyprojectProject {
    name: Option<String>,
    version: Option<String>,
    dynamic: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct PackageJson {
    name: Option<String>,
    private: Option<bool>,
}

/// A Cargo package's identity: its name, and whether it may reach crates.io.
pub(crate) struct CargoIdentity {
    pub name: String,
    pub publishable: bool,
}

/// Read the package name from Cargo.toml. `publish = false` opts out of
/// publication entirely; a registry list restricts publication to the named
/// registries, so crates.io is in play only when the list names it
/// ("crates-io"). The name is returned either way: a crate that never reaches
/// crates.io can still be installed locally from its path.
pub(crate) fn cargo_identity(root: &Path) -> Result<Option<CargoIdentity>> {
    let path = root.join("Cargo.toml");
    if !path.exists() {
        return Ok(None);
    }
    let content = std::fs::read_to_string(&path)?;
    let manifest: CargoManifest =
        toml::from_str(&content).map_err(|e| Error::Config(format!("parse Cargo.toml: {e}")))?;
    let Some(package) = manifest.package else {
        return Ok(None);
    };
    let Some(name) = package.name else {
        return Ok(None);
    };
    let publishable = match &package.publish {
        None => true,
        Some(toml::Value::Boolean(b)) => *b,
        Some(toml::Value::Array(registries)) => {
            registries.iter().any(|r| r.as_str() == Some("crates-io"))
        }
        Some(_) => true,
    };
    Ok(Some(CargoIdentity { name, publishable }))
}

/// One Cargo package belonging to this project, and where its manifest lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CargoLocalPackage {
    pub name: String,
    /// The directory `cargo install --path` records for this package. For a
    /// workspace member that is the member directory, not the workspace root.
    pub dir: PathBuf,
    pub bins: Vec<String>,
}

/// Every Cargo package this project could have a local install of.
///
/// A single-crate repo has exactly one, its root package. A workspace root
/// carries no `[package]` of its own, so its packages are its members; reading
/// only the root manifest makes such a project look like it has no Cargo
/// package at all, and `update-local` then reports "not installed locally" for
/// a binary it installed itself. A repo can be both, a root package that also
/// declares members, so neither branch excludes the other.
///
/// Members are resolved the way cargo resolves them, globs and `exclude`
/// included, so a crate cargo does not consider part of this workspace is not
/// claimed as this project's either. Nor is a member inside `excluded`: the
/// roots of independently released projects, whose crates are theirs even when
/// a shared workspace lists them.
pub(crate) fn cargo_local_packages(
    root: &Path,
    excluded: &[PathBuf],
) -> Result<Vec<CargoLocalPackage>> {
    let Some(manifest) = read_cargo_manifest(root)? else {
        return Ok(Vec::new());
    };
    let mut packages = Vec::new();
    if let Some(package) = local_package(root, &manifest) {
        packages.push(package);
    }

    let Some(workspace) = &manifest.workspace else {
        return Ok(packages);
    };
    let cargo_excluded = member_dirs(root, workspace.exclude.as_deref().unwrap_or(&[]));
    for dir in member_dirs(root, workspace.members.as_deref().unwrap_or(&[])) {
        if cargo_excluded.contains(&dir)
            || is_inside(&dir, excluded)
            || packages.iter().any(|p: &CargoLocalPackage| p.dir == dir)
        {
            continue;
        }
        let Some(member) = read_cargo_manifest(&dir)? else {
            continue;
        };
        if let Some(package) = local_package(&dir, &member) {
            packages.push(package);
        }
    }
    Ok(packages)
}

/// Whether `dir` lies inside one of `roots`. The roots are canonical, so the
/// directory is resolved too where it exists: a symlinked path into another
/// project is still that project's.
fn is_inside(dir: &Path, roots: &[PathBuf]) -> bool {
    if roots.is_empty() {
        return false;
    }
    let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    roots.iter().any(|root| dir.starts_with(root))
}

/// Expand `members`/`exclude` patterns into directories that exist. A pattern
/// that matches nothing contributes nothing, which is how cargo treats a stale
/// entry too.
fn member_dirs(root: &Path, patterns: &[String]) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for pattern in patterns {
        let joined = root.join(pattern);
        let Some(joined) = joined.to_str() else {
            continue;
        };
        let Ok(matches) = glob::glob(joined) else {
            continue;
        };
        for dir in matches.flatten().filter(|p| p.is_dir()) {
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    dirs
}

fn read_cargo_manifest(dir: &Path) -> Result<Option<CargoManifest>> {
    let path = dir.join("Cargo.toml");
    if !path.exists() {
        return Ok(None);
    }
    let content = std::fs::read_to_string(&path)?;
    let manifest = toml::from_str(&content)
        .map_err(|e| Error::Config(format!("parse {}: {e}", path.display())))?;
    Ok(Some(manifest))
}

/// The package a manifest declares, with the executables it installs.
///
/// Cargo's own rules: every `[[bin]]` names a binary, and on top of those it
/// infers one named after the package from `src/main.rs` and one per entry in
/// `src/bin`. Inference is per source file and yields to the explicit list, so a
/// `[[bin]]` claiming `src/main.rs` under some other name is the only binary
/// that file produces. `tasmota-cli` is the case in point: it builds `tasmota`
/// and nothing called `tasmota-cli`.
///
/// A library-only crate declares none, and saying otherwise is not harmless:
/// these names are what gets looked for on `$PATH`, so a name that does not
/// exist is reported as a binary missing from it.
///
/// A binary behind `required-features` is left out, because a plain `cargo
/// install` does not build it and so never puts it on `$PATH`. The two mistakes
/// are not equally cheap: leaving one out costs a missed shadow of a binary the
/// release does not ship, while including one turns every stale file of that
/// name into a failed release check. rumdl gates five benchmark binaries this
/// way and installs only `rumdl`.
fn local_package(dir: &Path, manifest: &CargoManifest) -> Option<CargoLocalPackage> {
    let package = manifest.package.as_ref()?;
    let name = package.name.clone()?;
    let explicit: Vec<&CargoBin> = manifest
        .bin
        .iter()
        .flatten()
        .filter(|b| b.required_features.as_deref().unwrap_or(&[]).is_empty())
        .collect();
    let mut bins: Vec<String> = explicit.iter().filter_map(|b| b.name.clone()).collect();

    // Only source files no `[[bin]]` speaks for are inferred from, and only a
    // `path` has to say so. Cargo locates a pathless entry by its name, which
    // is the name inference gives that same file, so the duplicate it would
    // produce is already suppressed by name below.
    let claimed: Vec<PathBuf> = manifest
        .bin
        .iter()
        .flatten()
        .filter_map(|b| b.path.as_ref())
        .map(|path| dir.join(path))
        .collect();
    let mut infer = |source: PathBuf, bin: String| {
        if !claimed.contains(&source) && !bins.contains(&bin) {
            bins.push(bin);
        }
    };
    // `autobins = false` turns inference off outright.
    if package.autobins.unwrap_or(true) {
        let main = dir.join("src/main.rs");
        if main.exists() {
            infer(main, name.clone());
        }
        let mut auto: Vec<(PathBuf, String)> = std::fs::read_dir(dir.join("src/bin"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| auto_bin(&entry.path()))
            .collect();
        // Directory order is not stable across filesystems, and this list
        // reaches the report.
        auto.sort();
        for (source, bin) in auto {
            infer(source, bin);
        }
    }

    Some(CargoLocalPackage {
        name,
        dir: dir.to_path_buf(),
        bins,
    })
}

/// The source file and binary name cargo infers from an entry in `src/bin`: a
/// `*.rs` file, or a directory holding its own `main.rs`.
fn auto_bin(path: &Path) -> Option<(PathBuf, String)> {
    let name = path.file_stem()?.to_str()?.to_string();
    if path.is_dir() {
        let main = path.join("main.rs");
        return main.exists().then_some((main, name));
    }
    (path.extension()? == "rs").then_some((path.to_path_buf(), name))
}

/// Where a Python distribution's version comes from, which is what decides
/// whether it belongs to the release being verified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DistVersion {
    /// Declared `dynamic`, so the build computes it - in practice from the tag
    /// being released.
    FromBuild,
    /// Written in the manifest, and so on its own release line unless it
    /// happens to equal the version being released.
    Pinned(String),
}

/// A Python distribution declared by one `pyproject.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Distribution {
    pub name: String,
    pub version: DistVersion,
    /// Whether the manifest is buildable as a package: it declares a
    /// `[build-system]`, or a `setup.py` beside it is the setuptools legacy
    /// build. `uv init` writes an application's manifest without either, and
    /// such a manifest is a project's own tooling, never a published wheel.
    pub buildable: bool,
}

/// Read the distribution a `pyproject.toml` declares. A file that names no
/// distribution (a tooling-only manifest carrying just `[tool.*]` tables)
/// declares nothing to publish.
fn read_distribution(path: &Path) -> Result<Option<Distribution>> {
    if !path.exists() {
        return Ok(None);
    }
    let content = std::fs::read_to_string(path)?;
    let pyproject: Pyproject = toml::from_str(&content)
        .map_err(|e| Error::Config(format!("parse {}: {e}", path.display())))?;
    let buildable = pyproject
        .build_system
        .as_ref()
        .is_some_and(toml::Value::is_table)
        || path
            .parent()
            .is_some_and(|dir| dir.join("setup.py").is_file());
    let Some(project) = pyproject.project else {
        return Ok(None);
    };
    let Some(name) = project.name else {
        return Ok(None);
    };
    let dynamic = project
        .dynamic
        .unwrap_or_default()
        .iter()
        .any(|field| field == "version");
    let version = match project.version {
        Some(v) if !dynamic => DistVersion::Pinned(v),
        _ => DistVersion::FromBuild,
    };
    Ok(Some(Distribution {
        name,
        version,
        buildable,
    }))
}

/// The PyPI distributions release `version` publishes, root first.
///
/// The root manifest is this project's own distribution and stands on its
/// own. Anything packaged below the root is only part of the release when the
/// release actually publishes to PyPI, and only when its version comes from
/// this release rather than a line of its own: a companion SDK pinned to 0.2.0
/// is published by the same workflow but is not part of 1.2.3, and checking it
/// there reports a missing package for a correct release. With no `version`,
/// only distributions whose version comes from the build belong.
///
/// A pinned version equal to the release is a coincidence unless the manifest
/// builds a package at all: the `0.1.0` that `uv init` gives a sample app
/// matches a project's first release, and the sample is published by nothing.
///
/// Only Python manifests and the release workflows are read, so a broken
/// manifest of another ecosystem cannot fail a caller that asks about PyPI
/// alone.
pub(crate) fn pypi_distributions(
    root: &Path,
    version: Option<&str>,
    excluded: &[PathBuf],
) -> Result<Vec<String>> {
    let mut pypi: Vec<String> = pypi_project_name(root)?.into_iter().collect();
    if publishes_to_pypi(&workflows_content(root)) {
        for dist in packaged_distributions(root, PACKAGING_SCAN_DEPTH, excluded)? {
            let belongs = match &dist.version {
                DistVersion::FromBuild => true,
                DistVersion::Pinned(pinned) => dist.buildable && version == Some(pinned.as_str()),
            };
            if belongs && !pypi.contains(&dist.name) {
                pypi.push(dist.name);
            }
        }
    }
    Ok(pypi)
}

/// Read the distribution name from pyproject.toml.
pub(crate) fn pypi_project_name(root: &Path) -> Result<Option<String>> {
    Ok(read_distribution(&root.join("pyproject.toml"))?.map(|d| d.name))
}

/// How deep below the root a packaged distribution's manifest is looked for.
/// `packaging/python/pyproject.toml` is the shape this exists for; the limit
/// keeps the scan off the deep trees that sample apps and benchmark fixtures
/// live in.
const PACKAGING_SCAN_DEPTH: usize = 3;

/// Whether a directory can hold a manifest of something this repo publishes.
/// Hidden directories are where worktrees keep entire second copies of the
/// tree, and scanning one yields the same distribution again from another
/// checkout. The rest are build output and test material: never the source of
/// a published distribution.
fn is_scannable(name: &str) -> bool {
    const NEVER: [&str; 10] = [
        "node_modules",
        "target",
        "dist",
        "build",
        "venv",
        "vendor",
        "__pycache__",
        "site-packages",
        "tests",
        "fixtures",
    ];
    !name.starts_with('.') && !NEVER.contains(&name)
}

/// Python distributions this repo packages below its root, nearest first.
///
/// The root's own manifest is not included: it is read directly, and is a
/// target whether or not anything else says the repo publishes. Nothing inside
/// `excluded` is scanned: an independently released project's distribution
/// belongs to its own releases, whatever version it happens to carry.
///
/// In a git checkout only manifests git tracks count. A release publishes what
/// the repository holds, so a scratch project in the working tree (ignored, not
/// yet added, or reached through a symlink into another project) is published
/// by nothing. Outside a checkout there is no such record and every manifest
/// counts.
fn packaged_distributions(
    root: &Path,
    max_depth: usize,
    excluded: &[PathBuf],
) -> Result<Vec<Distribution>> {
    let tracked_only = crate::git::is_work_tree(root).unwrap_or(false);
    let mut found = Vec::new();
    let mut frontier = vec![root.to_path_buf()];
    for _ in 0..max_depth {
        let mut next = Vec::new();
        for dir in frontier {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            // Directory order is not stable across filesystems, and this list
            // decides the order targets are reported in.
            let mut dirs: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(is_scannable)
                })
                .filter(|p| !is_inside(p, excluded))
                .collect();
            dirs.sort();
            for dir in dirs {
                let manifest = dir.join("pyproject.toml");
                let ours = !tracked_only
                    || manifest
                        .strip_prefix(root)
                        .is_ok_and(|rel| crate::git::is_tracked(root, rel).unwrap_or(false));
                if ours && let Some(dist) = read_distribution(&manifest)? {
                    found.push(dist);
                }
                next.push(dir);
            }
        }
        frontier = next;
    }
    Ok(found)
}

/// Whether a workflow publishes to PyPI. This is the same kind of evidence the
/// ghcr and Homebrew targets are detected from: what the release actually does,
/// rather than what the root of the repo happens to declare.
fn publishes_to_pypi(workflows: &str) -> bool {
    const MARKERS: [&str; 3] = ["pypa/gh-action-pypi-publish", "twine upload", "uv publish"];
    MARKERS.iter().any(|marker| workflows.contains(marker))
}

/// Read the package name from package.json. A private package is never
/// published and never installed globally from a registry, so it reads as no
/// name at all.
pub(crate) fn npm_package_name(root: &Path) -> Result<Option<String>> {
    let path = root.join("package.json");
    if !path.exists() {
        return Ok(None);
    }
    let content = std::fs::read_to_string(&path)?;
    let package: PackageJson = serde_json::from_str(&content)
        .map_err(|e| Error::Config(format!("parse {}: {e}", path.display())))?;
    if package.private == Some(true) {
        return Ok(None);
    }
    Ok(package.name)
}

/// Extract "owner/repo" from a normalized https remote URL.
fn owner_repo(remote_url: &str) -> Option<(String, String)> {
    let path = remote_url.strip_prefix("https://github.com/")?;
    let (owner, repo) = path.split_once('/')?;
    if owner.is_empty() || repo.is_empty() {
        return None;
    }
    Some((owner.to_string(), repo.to_string()))
}

/// Concatenated content of all workflow files, for publish-step detection.
fn workflows_content(root: &Path) -> String {
    let dir = root.join(".github/workflows");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return String::new();
    };
    let mut content = String::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let is_yaml = path.extension().is_some_and(|e| e == "yml" || e == "yaml");
        if is_yaml && let Ok(text) = std::fs::read_to_string(&path) {
            content.push_str(&text);
            content.push('\n');
        }
    }
    content
}

/// Detect the publish targets for the repo at `root`.
///
/// `remote_url` is the normalized origin URL (from `git::remote_url`); GitHub
/// targets (tag, release, homebrew defaults, ghcr defaults) require it.
///
/// `tag_only` is the project type's default (`ProjectType::
/// publishes_only_git_tag`): when true (e.g. an Ansible collection consumed by
/// git ref), the git tag is the entire release, so detection stops at the tag
/// and never adds a GitHub Release or any registry target inferred from
/// incidental package metadata (a tooling-only `pyproject.toml`, a companion
/// `Cargo.toml`, etc.).
///
/// `version` is the release being verified. It decides which packaged-in-a-
/// subdirectory distributions belong to this release: one pinned to a version
/// of its own is a separately-versioned companion, not part of it. A caller
/// with no release in hand (`update_local`, which only wants the Homebrew
/// target) passes None and gets only the packages that need no such judgement.
pub fn detect_targets(
    root: &Path,
    config: &VerifyConfig,
    remote_url: Option<&str>,
    tag_only: bool,
    version: Option<&str>,
) -> Result<Vec<Target>> {
    detect_targets_in(
        root,
        config,
        remote_url,
        tag_only,
        &Scope::all(version, &[]),
    )
}

/// [`detect_targets`] within a [`Scope`]: nothing inside `scope.excluded` is
/// scanned for packaged distributions, and only the manifests of wanted
/// targets are read.
pub(crate) fn detect_targets_in(
    root: &Path,
    config: &VerifyConfig,
    remote_url: Option<&str>,
    tag_only: bool,
    scope: &Scope,
) -> Result<Vec<Target>> {
    let github = remote_url.and_then(owner_repo);
    let mut targets = Vec::new();

    if tag_only {
        // The git tag is the entire release. The remote tag check uses
        // `git ls-remote origin`, which works for any Git host, so the tag
        // target needs only a remote, not specifically a GitHub one. This
        // matters: collections are commonly hosted on GitLab / internal Git.
        // Nothing else is published, so detection stops here.
        if remote_url.is_some() {
            targets.push(Target::Tag);
        }
        targets.retain(|t| !config.skip.iter().any(|s| s == t.name()));
        return Ok(targets);
    }

    if github.is_some() {
        targets.push(Target::Tag);
        targets.push(Target::Release);
    }

    let workflows = workflows_content(root);
    let homebrew = github.is_some() && (workflows.contains("homebrew-tap") || config.tap.is_some());

    // The crate name is captured even when the crate is unpublishable: it is the
    // Homebrew formula default, since the formula is named after the installed
    // binary rather than the repo. Cargo.toml is read only when a wanted target
    // takes its name from it.
    let names_formula = homebrew && scope.wants(config, "homebrew") && config.formula.is_none();
    let cargo = match scope.wants(config, "crates") || names_formula {
        true => cargo_identity(root)?,
        false => None,
    };
    let crate_name = cargo.as_ref().map(|c| c.name.clone());
    if let Some(cargo) = cargo
        && cargo.publishable
    {
        targets.push(Target::Crates { name: cargo.name });
    }

    if scope.wants(config, "pypi") {
        for name in pypi_distributions(root, scope.version, scope.excluded)? {
            targets.push(Target::Pypi { name });
        }
    }

    if scope.wants(config, "npm")
        && let Some(name) = npm_package_name(root)?
    {
        targets.push(Target::Npm { name });
    }

    if let Some((owner, repo)) = &github {
        if homebrew {
            targets.push(Target::Homebrew {
                tap: config
                    .tap
                    .clone()
                    .unwrap_or_else(|| format!("{owner}/homebrew-tap")),
                formulas: formula_candidates(
                    config.formula.as_deref(),
                    crate_name.as_deref(),
                    repo,
                ),
            });
        }
        if workflows.contains("ghcr.io") || config.image.is_some() {
            targets.push(Target::Ghcr {
                image: config
                    .image
                    .clone()
                    .unwrap_or_else(|| format!("{owner}/{repo}").to_lowercase()),
            });
        }
    }

    targets.retain(|t| !config.skip.iter().any(|s| s == t.name()));
    Ok(targets)
}

/// Every target name, in the order targets are reported.
const TARGET_NAMES: [&str; 7] = [
    "tag", "release", "crates", "pypi", "npm", "homebrew", "ghcr",
];

pub(crate) fn known_target(name: &str) -> Result<()> {
    if TARGET_NAMES.contains(&name) {
        Ok(())
    } else {
        Err(Error::Config(format!(
            "unknown target '{name}': valid targets are {}",
            TARGET_NAMES.join(", ")
        )))
    }
}

fn parse_target_list(list: &str) -> Result<Vec<String>> {
    list.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| known_target(s).map(|()| s.to_string()))
        .collect()
}

/// Resolve a literal `verify.targets` list against the project's own
/// manifests and configuration, with no inference from workflows and no scan
/// below the project root.
///
/// Every declared target must resolve to something checkable: a declared
/// registry whose manifest names no publishable package is a configuration
/// error, not a target to leave out. With `require_identity`, which is how a
/// named project in a monorepo is resolved, the repository supplies no
/// identity either: its name is the monorepo's, not the project's, so the
/// Homebrew tap and formula and the ghcr image must all be configured.
/// `verify.skip` removes declared targets and must name known ones. A declared
/// target that `wanted` rejects is validated by name but not resolved, so its
/// manifest is never read.
pub(crate) fn declared_targets(
    root: &Path,
    config: &VerifyConfig,
    remote_url: Option<&str>,
    declared: &[String],
    require_identity: bool,
    wanted: &dyn Fn(&str) -> bool,
) -> Result<Vec<Target>> {
    if declared.is_empty() {
        return Err(Error::Config("verify.targets cannot be empty".to_string()));
    }
    for name in &config.skip {
        known_target(name).map_err(|e| Error::Config(format!("verify.skip: {e}")))?;
    }
    let github = remote_url.and_then(owner_repo);
    let missing = |what: &str| Error::Config(format!("verify target {what}"));
    let mut seen: Vec<&str> = Vec::new();
    let mut targets = Vec::new();
    for name in declared {
        known_target(name).map_err(|e| Error::Config(format!("verify.targets: {e}")))?;
        if seen.contains(&name.as_str()) {
            return Err(Error::Config(format!(
                "verify.targets: duplicate target '{name}'"
            )));
        }
        seen.push(name);
        if config.skip.contains(name) || !wanted(name) {
            continue;
        }
        let target = match name.as_str() {
            "tag" => {
                remote_url.ok_or_else(|| missing("'tag' requires an origin remote"))?;
                Target::Tag
            }
            "release" => {
                github
                    .as_ref()
                    .ok_or_else(|| missing("'release' requires a GitHub origin remote"))?;
                Target::Release
            }
            "crates" => {
                let cargo = cargo_identity(root)?
                    .ok_or_else(|| missing("'crates' requires a [package] in Cargo.toml"))?;
                if !cargo.publishable {
                    return Err(missing(&format!(
                        "'crates': {} is not published to crates.io",
                        cargo.name
                    )));
                }
                Target::Crates { name: cargo.name }
            }
            "pypi" => Target::Pypi {
                name: pypi_project_name(root)?
                    .ok_or_else(|| missing("'pypi' requires [project].name in pyproject.toml"))?,
            },
            "npm" => Target::Npm {
                name: npm_package_name(root)?.ok_or_else(|| {
                    missing("'npm' requires a non-private package.json with a name")
                })?,
            },
            "homebrew" => {
                let inferable = github.as_ref().filter(|_| !require_identity);
                let tap = match (&config.tap, inferable) {
                    (Some(tap), _) => tap.clone(),
                    (None, Some((owner, _))) => format!("{owner}/homebrew-tap"),
                    (None, None) => return Err(missing("'homebrew' requires verify.tap")),
                };
                let formulas = match (&config.formula, inferable) {
                    (Some(formula), _) => vec![formula.clone()],
                    (None, Some((_, repo))) => {
                        let crate_name = cargo_identity(root)?.map(|c| c.name);
                        formula_candidates(None, crate_name.as_deref(), repo)
                    }
                    (None, None) => return Err(missing("'homebrew' requires verify.formula")),
                };
                Target::Homebrew { tap, formulas }
            }
            "ghcr" => Target::Ghcr {
                image: match (&config.image, github.as_ref().filter(|_| !require_identity)) {
                    (Some(image), _) => image.clone(),
                    (None, Some((owner, repo))) => format!("{owner}/{repo}").to_lowercase(),
                    (None, None) => return Err(missing("'ghcr' requires verify.image")),
                },
            },
            _ => unreachable!("known_target accepted '{name}'"),
        };
        targets.push(target);
    }
    Ok(targets)
}

/// Apply --targets / --skip CLI filters (comma-separated names).
pub fn filter_targets(
    targets: Vec<Target>,
    only: Option<&str>,
    skip: Option<&str>,
) -> Result<Vec<Target>> {
    let mut targets = targets;
    if let Some(only) = only {
        let keep = parse_target_list(only)?;
        targets.retain(|t| keep.iter().any(|k| k == t.name()));
    }
    if let Some(skip) = skip {
        let drop = parse_target_list(skip)?;
        targets.retain(|t| !drop.iter().any(|k| k == t.name()));
    }
    Ok(targets)
}

/// [`filter_targets`] for detected targets: `--targets` may only name targets
/// that were detected, so a run never passes without checking everything it was
/// asked for. A target `--skip` also names is not a request.
///
/// `configured_skip` is `verify.skip`, which removes a target before detection
/// and is named as the reason when it does.
pub(crate) fn select_detected(
    targets: Vec<Target>,
    configured_skip: &[String],
    only: Option<&str>,
    skip: Option<&str>,
) -> Result<Vec<Target>> {
    let requested = only.map(parse_target_list).transpose()?.unwrap_or_default();
    let skipped = skip.map(parse_target_list).transpose()?.unwrap_or_default();
    for name in requested {
        if skipped.contains(&name) || targets.iter().any(|t| t.name() == name) {
            continue;
        }
        return Err(Error::Config(if configured_skip.contains(&name) {
            format!("target '{name}' is skipped by verify.skip in vership.toml")
        } else {
            format!(
                "target '{name}' was not detected for this project; \
                 if it publishes there, declare verify.targets in vership.toml"
            )
        }));
    }
    filter_targets(targets, only, skip)
}

/// [`filter_targets`] for a declared target list: `--targets` may only narrow
/// it, so naming a target the project does not verify is an error rather than
/// a request quietly dropped.
///
/// `available` is the declared list minus `verify.skip`: the contract a
/// request is checked against and named in the error, whatever subset of it
/// this run resolved.
pub(crate) fn narrow_targets(
    targets: Vec<Target>,
    available: &[&str],
    only: Option<&str>,
    skip: Option<&str>,
) -> Result<Vec<Target>> {
    if let Some(only) = only {
        for name in parse_target_list(only)? {
            if !available.contains(&name.as_str()) {
                return Err(Error::Config(format!(
                    "target '{name}' is not one of this project's verify targets ({})",
                    available.join(", ")
                )));
            }
        }
    }
    filter_targets(targets, only, skip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_build_system_table_makes_a_manifest_buildable() {
        let tmp = tempfile::tempdir().unwrap();
        let read = |body: &str| {
            let path = tmp.path().join("pyproject.toml");
            std::fs::write(&path, body).unwrap();
            read_distribution(&path).unwrap().unwrap().buildable
        };
        let project = "[project]\nname = \"x\"\nversion = \"0.1.0\"\n";
        assert!(!read(project));
        assert!(!read(&format!("build-system = false\n{project}")));
        assert!(read(&format!(
            "{project}[build-system]\nrequires = [\"hatchling\"]\n"
        )));
    }

    #[test]
    fn formula_candidates_prefers_crate_then_repo() {
        // repo != crate (the clispec-cli case): probe the crate name first, then
        // the repo name, so a `clispec` formula in a `clispec-cli` repo is found.
        let c = formula_candidates(None, Some("clispec"), "clispec-cli");
        assert_eq!(c, vec!["clispec".to_string(), "clispec-cli".to_string()]);
    }

    #[test]
    fn formula_candidates_dedupes_when_crate_equals_repo() {
        let c = formula_candidates(None, Some("foo"), "foo");
        assert_eq!(c, vec!["foo".to_string()]);
    }

    #[test]
    fn formula_candidates_honors_explicit_config() {
        let c = formula_candidates(Some("custom"), Some("foo"), "bar");
        assert_eq!(c, vec!["custom".to_string()]);
    }

    #[test]
    fn formula_candidates_falls_back_to_repo_without_crate() {
        let c = formula_candidates(None, None, "bar");
        assert_eq!(c, vec!["bar".to_string()]);
    }

    /// Write a manifest at `dir/Cargo.toml`, creating the directory.
    fn manifest(root: &Path, dir: &str, body: &str) {
        let dir = root.join(dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Cargo.toml"), body).unwrap();
    }

    fn names(packages: &[CargoLocalPackage]) -> Vec<&str> {
        packages.iter().map(|p| p.name.as_str()).collect()
    }

    /// Create `dir/src/<rel>` with placeholder contents.
    fn source(root: &Path, dir: &str, rel: &str) {
        let path = root.join(dir).join("src").join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "fn main() {}\n").unwrap();
    }

    #[test]
    fn a_single_crate_project_yields_its_root_package() {
        let tmp = tempfile::tempdir().unwrap();
        manifest(tmp.path(), ".", "[package]\nname = \"rumdl\"\n");
        source(tmp.path(), ".", "main.rs");
        let packages = cargo_local_packages(tmp.path(), &[]).unwrap();
        assert_eq!(names(&packages), vec!["rumdl"]);
        assert_eq!(packages[0].dir, tmp.path());
        assert_eq!(
            packages[0].bins,
            vec!["rumdl".to_string()],
            "src/main.rs gives one binary named after the package"
        );
    }

    #[test]
    fn a_library_only_crate_declares_no_binary() {
        // These names are what gets looked for on PATH. Defaulting to the
        // package name would report every library crate in a workspace as a
        // binary missing from PATH.
        let tmp = tempfile::tempdir().unwrap();
        manifest(tmp.path(), ".", "[package]\nname = \"husker-core\"\n");
        source(tmp.path(), ".", "lib.rs");
        let packages = cargo_local_packages(tmp.path(), &[]).unwrap();
        assert_eq!(names(&packages), vec!["husker-core"]);
        assert!(packages[0].bins.is_empty(), "got {:?}", packages[0].bins);
    }

    #[test]
    fn extra_binaries_under_src_bin_are_found() {
        let tmp = tempfile::tempdir().unwrap();
        manifest(tmp.path(), ".", "[package]\nname = \"tool\"\n");
        source(tmp.path(), ".", "main.rs");
        source(tmp.path(), ".", "bin/helper.rs");
        source(tmp.path(), ".", "bin/nested/main.rs");
        // Not a binary: no extension cargo builds, and no main.rs beside it.
        source(tmp.path(), ".", "bin/notes.txt");
        let packages = cargo_local_packages(tmp.path(), &[]).unwrap();
        assert_eq!(
            packages[0].bins,
            vec![
                "tool".to_string(),
                "helper".to_string(),
                "nested".to_string()
            ]
        );
    }

    #[test]
    fn a_virtual_workspace_yields_its_members() {
        // The husker shape, and the bug this fixes: the root manifest declares
        // no package at all, so reading it alone reports a project with no
        // Cargo package and `update-local` silently does nothing.
        let tmp = tempfile::tempdir().unwrap();
        manifest(tmp.path(), ".", "[workspace]\nmembers = [\"crates/*\"]\n");
        manifest(
            tmp.path(),
            "crates/husker",
            "[package]\nname = \"husker\"\n",
        );
        manifest(
            tmp.path(),
            "crates/husker-core",
            "[package]\nname = \"husker-core\"\n",
        );

        let packages = cargo_local_packages(tmp.path(), &[]).unwrap();
        let mut found = names(&packages);
        found.sort();
        assert_eq!(found, vec!["husker", "husker-core"]);

        // The member directory, not the workspace root: that is what `cargo
        // install --path` records and what ownership is decided against.
        let husker = packages.iter().find(|p| p.name == "husker").unwrap();
        assert_eq!(husker.dir, tmp.path().join("crates/husker"));

        // The negative control, against the same fixture: without member
        // resolution the root manifest names nothing.
        assert!(
            cargo_identity(tmp.path()).unwrap().is_none(),
            "the root of a virtual workspace has no package of its own"
        );
    }

    #[test]
    fn a_root_package_that_also_has_members_yields_both() {
        let tmp = tempfile::tempdir().unwrap();
        manifest(
            tmp.path(),
            ".",
            "[package]\nname = \"top\"\n\n[workspace]\nmembers = [\"sub\"]\n",
        );
        manifest(tmp.path(), "sub", "[package]\nname = \"sub\"\n");
        let packages = cargo_local_packages(tmp.path(), &[]).unwrap();
        let mut found = names(&packages);
        found.sort();
        assert_eq!(found, vec!["sub", "top"]);
    }

    #[test]
    fn an_excluded_directory_is_not_this_projects_package() {
        // cargo does not consider an excluded crate part of the workspace, so
        // neither does this: claiming it would let `update-local` reinstall a
        // crate that belongs to some other project.
        let tmp = tempfile::tempdir().unwrap();
        manifest(
            tmp.path(),
            ".",
            "[workspace]\nmembers = [\"crates/*\"]\nexclude = [\"crates/vendored\"]\n",
        );
        manifest(tmp.path(), "crates/mine", "[package]\nname = \"mine\"\n");
        manifest(
            tmp.path(),
            "crates/vendored",
            "[package]\nname = \"vendored\"\n",
        );
        let packages = cargo_local_packages(tmp.path(), &[]).unwrap();
        assert_eq!(names(&packages), vec!["mine"]);
    }

    #[test]
    fn an_explicit_bin_list_is_what_gets_scanned() {
        let tmp = tempfile::tempdir().unwrap();
        manifest(
            tmp.path(),
            ".",
            "[package]\nname = \"tool\"\n\n[[bin]]\nname = \"tl\"\n\n[[bin]]\nname = \"tool-lsp\"\n",
        );
        let packages = cargo_local_packages(tmp.path(), &[]).unwrap();
        assert_eq!(
            packages[0].bins,
            vec!["tl".to_string(), "tool-lsp".to_string()],
            "an explicit [[bin]] list replaces the package-name default"
        );
    }

    #[test]
    fn a_renamed_binary_does_not_also_answer_to_its_package_name() {
        // tasmota-cli's shape: one `[[bin]]` claiming src/main.rs under another
        // name. Inferring the package name from that same file as well invents
        // a `tasmota-cli` executable, which is then reported missing from PATH
        // for the rest of the project's life.
        let tmp = tempfile::tempdir().unwrap();
        manifest(
            tmp.path(),
            ".",
            "[package]\nname = \"tasmota-cli\"\n\n[[bin]]\nname = \"tasmota\"\npath = \"src/main.rs\"\n",
        );
        source(tmp.path(), ".", "main.rs");
        let packages = cargo_local_packages(tmp.path(), &[]).unwrap();
        assert_eq!(packages[0].bins, vec!["tasmota".to_string()]);
    }

    #[test]
    fn two_binaries_built_from_one_source_are_both_scanned() {
        // shelly-cli's shape, and the control for the test above: the same file
        // twice under two names really does install two executables, so
        // suppressing inference must not suppress the explicit list with it.
        let tmp = tempfile::tempdir().unwrap();
        manifest(
            tmp.path(),
            ".",
            "[package]\nname = \"shelly-cli\"\n\n[[bin]]\nname = \"shelly\"\npath = \"src/main.rs\"\n\n[[bin]]\nname = \"shelly-cli\"\npath = \"src/main.rs\"\n",
        );
        source(tmp.path(), ".", "main.rs");
        let packages = cargo_local_packages(tmp.path(), &[]).unwrap();
        assert_eq!(
            packages[0].bins,
            vec!["shelly".to_string(), "shelly-cli".to_string()]
        );
    }

    #[test]
    fn a_binary_declared_and_inferred_is_listed_once() {
        // `[[bin]] name = "helper"` with no path and a src/bin/helper.rs are
        // the same executable, reached explicitly and by inference. Listing it
        // twice would scan PATH for it twice and report it twice.
        let tmp = tempfile::tempdir().unwrap();
        manifest(
            tmp.path(),
            ".",
            "[package]\nname = \"tool\"\n\n[[bin]]\nname = \"helper\"\n",
        );
        source(tmp.path(), ".", "main.rs");
        source(tmp.path(), ".", "bin/helper.rs");
        let packages = cargo_local_packages(tmp.path(), &[]).unwrap();
        assert_eq!(
            packages[0].bins,
            vec!["helper".to_string(), "tool".to_string()],
            "helper once, and src/main.rs still gives `tool`"
        );
    }

    #[test]
    fn a_feature_gated_binary_is_not_expected_on_path() {
        // rumdl's shape: benchmark binaries a plain `cargo install` never
        // builds. Looking for them finds whatever old file happens to carry the
        // name, and reports the release as shadowed by it.
        let tmp = tempfile::tempdir().unwrap();
        manifest(
            tmp.path(),
            ".",
            "[package]\nname = \"rumdl\"\n\n[[bin]]\nname = \"rumdl\"\npath = \"src/main.rs\"\n\n[[bin]]\nname = \"benchmark\"\npath = \"benchmark/bin/benchmark.rs\"\nrequired-features = [\"build-benchmarks\"]\n",
        );
        source(tmp.path(), ".", "main.rs");
        let packages = cargo_local_packages(tmp.path(), &[]).unwrap();
        assert_eq!(
            packages[0].bins,
            vec!["rumdl".to_string()],
            "only what `cargo install` puts on PATH"
        );
    }

    #[test]
    fn an_ungated_binary_is_still_expected_on_path() {
        // The control: the same manifest without the gate declares both, so the
        // test above is the gate working rather than a second [[bin]] being
        // dropped.
        let tmp = tempfile::tempdir().unwrap();
        manifest(
            tmp.path(),
            ".",
            "[package]\nname = \"rumdl\"\n\n[[bin]]\nname = \"rumdl\"\npath = \"src/main.rs\"\n\n[[bin]]\nname = \"benchmark\"\npath = \"benchmark/bin/benchmark.rs\"\n",
        );
        source(tmp.path(), ".", "main.rs");
        let packages = cargo_local_packages(tmp.path(), &[]).unwrap();
        assert_eq!(
            packages[0].bins,
            vec!["rumdl".to_string(), "benchmark".to_string()]
        );
    }

    #[test]
    fn autobins_false_leaves_only_the_declared_binaries() {
        let tmp = tempfile::tempdir().unwrap();
        manifest(
            tmp.path(),
            ".",
            "[package]\nname = \"tool\"\nautobins = false\n\n[[bin]]\nname = \"tl\"\npath = \"src/main.rs\"\n",
        );
        source(tmp.path(), ".", "main.rs");
        source(tmp.path(), ".", "bin/helper.rs");
        let packages = cargo_local_packages(tmp.path(), &[]).unwrap();
        assert_eq!(
            packages[0].bins,
            vec!["tl".to_string()],
            "src/bin/helper.rs is not inferred when inference is off"
        );
    }

    #[test]
    fn a_project_with_no_cargo_manifest_yields_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(cargo_local_packages(tmp.path(), &[]).unwrap().is_empty());
    }

    #[test]
    fn a_member_pattern_matching_nothing_is_not_an_error() {
        // A stale members entry is how a repo mid-refactor looks; cargo ignores
        // it, and a hard error here would fail `update-local` for the whole
        // project over a directory nobody installs from.
        let tmp = tempfile::tempdir().unwrap();
        manifest(tmp.path(), ".", "[workspace]\nmembers = [\"gone/*\"]\n");
        assert!(cargo_local_packages(tmp.path(), &[]).unwrap().is_empty());
    }
}
