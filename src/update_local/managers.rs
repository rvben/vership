use std::path::{Path, PathBuf};
use std::process::Command;

use crate::error::{Error, Result};

/// A package manager that can hold a local install of a released package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manager {
    Cargo,
    Uv,
    Npm,
    Brew,
}

impl Manager {
    pub const ALL: [Manager; 4] = [Manager::Cargo, Manager::Uv, Manager::Npm, Manager::Brew];

    pub fn name(self) -> &'static str {
        match self {
            Manager::Cargo => "cargo",
            Manager::Uv => "uv",
            Manager::Npm => "npm",
            Manager::Brew => "brew",
        }
    }
}

/// Where an install came from, which decides whether and how it can be
/// refreshed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// The manager's default registry: crates.io, PyPI, the npm registry, a tap.
    Registry,
    /// A local directory, as with `cargo install --path`.
    Path(PathBuf),
    /// Somewhere we will not reinstall from, such as a git URL or an alternate
    /// registry. Reinstalling would fetch different code than was released.
    Foreign(String),
}

/// One install of this project's package found on this machine.
#[derive(Debug, Clone)]
pub struct Install {
    pub manager: Manager,
    pub package: String,
    pub version: String,
    pub source: Source,
    /// Executable names this install provides.
    pub bins: Vec<String>,
    /// Canonical paths of those executables, where the manager reports them.
    pub bin_paths: Vec<PathBuf>,
    /// Canonical directory every file of this install lives under, where known.
    pub root: Option<PathBuf>,
}

/// Run a command and hand back whether it succeeded together with its stdout.
/// `None` means the program is not installed, which is never an error here: a
/// machine without npm simply has no npm installs.
fn capture(program: &str, args: &[&str]) -> Option<(bool, String)> {
    let output = Command::new(program).args(args).output().ok()?;
    Some((
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
    ))
}

fn canonical(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path).ok()
}

// --- cargo ---

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CargoEntry {
    pub name: String,
    pub version: String,
    pub source: Source,
    pub bins: Vec<String>,
}

/// Parse `cargo install --list`. Entries are a header line ending in `:`,
/// followed by indented executable names:
///
/// ```text
/// rumdl v0.2.29:
///     rumdl
/// husker v0.4.39 (/Users/ruben/Projects/husker):
///     husker
/// bwbackup v0.1.0 (https://github.com/snoyberg/bwbackup#9e3bc12f):
///     bwbackup
/// ```
pub(crate) fn parse_cargo_install_list(text: &str) -> Vec<CargoEntry> {
    let mut entries: Vec<CargoEntry> = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if line.starts_with([' ', '\t']) {
            if let Some(entry) = entries.last_mut() {
                entry.bins.push(line.trim().to_string());
            }
            continue;
        }
        if let Some(entry) = parse_cargo_header(line) {
            entries.push(entry);
        }
    }
    entries
}

fn parse_cargo_header(line: &str) -> Option<CargoEntry> {
    let head = line.trim_end().strip_suffix(':')?;
    let (head, source) = match head.strip_suffix(')').and_then(|h| h.rsplit_once(" (")) {
        Some((rest, source)) => (rest, classify_cargo_source(source)),
        None => (head, Source::Registry),
    };
    let (name, version) = head.trim().rsplit_once(' ')?;
    let version = version.strip_prefix('v')?;
    if name.is_empty() || version.is_empty() {
        return None;
    }
    Some(CargoEntry {
        name: name.to_string(),
        version: version.to_string(),
        source,
        bins: Vec::new(),
    })
}

/// An absolute directory is a `--path` install. Everything else names a source
/// we cannot reproduce with a plain `cargo install`: a git URL, an alternate
/// registry.
fn classify_cargo_source(source: &str) -> Source {
    if is_absolute_dir(source, cfg!(windows)) {
        Source::Path(PathBuf::from(source))
    } else {
        Source::Foreign(source.to_string())
    }
}

/// Whether the install list's `source` is an absolute directory as cargo
/// prints one on this system: `/...` on unix, a drive (`C:\...`) or a share
/// (`\\server\...`) on Windows.
fn is_absolute_dir(source: &str, windows: bool) -> bool {
    if !windows {
        return source.starts_with('/');
    }
    let drive = source.as_bytes();
    source.starts_with(r"\\")
        || (drive.len() >= 3
            && drive[0].is_ascii_alphabetic()
            && drive[1] == b':'
            && matches!(drive[2], b'\\' | b'/'))
}

/// What `cargo_bin_paths` reads the filesystem through, so the tests drive a
/// fake one.
pub(crate) struct CargoLookup<'a> {
    /// A file's text, or `None` when it cannot be read.
    pub read: &'a dyn Fn(&Path) -> Option<String>,
    /// The path with every symlink resolved, or `None` when nothing is there.
    pub canonical: &'a dyn Fn(&Path) -> Option<PathBuf>,
    /// Where a symlink points, as written in it; `None` for anything else.
    pub read_link: &'a dyn Fn(&Path) -> Option<PathBuf>,
    /// What a version manager's shim of a name hands off to (see
    /// `pathscan::mise_shim_target`); `None` for a program itself.
    pub dispatch: &'a dyn Fn(&Path, &str) -> Option<PathBuf>,
    /// Cargo's default install roots (see [`default_roots`]), tried for every
    /// copy after the roots its own path leads to.
    pub roots: &'a [PathBuf],
}

/// The install roots cargo may use, in its own order: `$CARGO_INSTALL_ROOT`,
/// else an `install.root` of its configuration, else `$CARGO_HOME`, else
/// `~/.cargo`. All of them are returned, as a root is only ever a candidate,
/// and only absolute ones, as a relative one depends on where cargo was run.
pub(crate) fn default_roots(
    install_root: Option<std::ffi::OsString>,
    configured: Vec<PathBuf>,
    cargo_home: Option<std::ffi::OsString>,
    home: Option<PathBuf>,
) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let given = install_root
        .map(PathBuf::from)
        .into_iter()
        .chain(configured)
        .chain(cargo_home.map(PathBuf::from));
    for root in given.chain(home.map(|home| home.join(".cargo"))) {
        if root.is_absolute() && !roots.contains(&root) {
            roots.push(root);
        }
    }
    roots
}

/// Every `install.root` named in cargo's configuration files under
/// `cargo_home`: the older `config`, which cargo reads when both exist, then
/// `config.toml`. Both are kept, as a root is only a candidate.
pub(crate) fn configured_roots(
    cargo_home: &Path,
    read: impl Fn(&Path) -> Option<String>,
) -> Vec<PathBuf> {
    ["config", "config.toml"]
        .iter()
        .filter_map(|name| {
            let text = read(&cargo_home.join(name))?;
            let value: toml::Value = toml::from_str(&text).ok()?;
            value
                .get("install")?
                .get("root")?
                .as_str()
                .map(PathBuf::from)
        })
        .collect()
}

/// The longest chain of symlinks followed before giving up, as the kernel does.
const MAX_SYMLINK_HOPS: usize = 40;

/// The executables reachable on `path_dirs` that this cargo install put there,
/// as their canonical paths.
///
/// Cargo installs an executable as `<root>/bin/<name>` and records it in
/// `<root>/.crates.toml`, the file `cargo install --list` reads back. A copy
/// on `$PATH`, or the executable a mise shim there hands off to, is this
/// install's when some root records this package, version and source providing
/// that executable, and that root's `bin/<name>` is this very file. The roots
/// tried are where the copy's symlinks lead hop by hop and where it finally
/// resolves, so a symlink into a root and a root whose `bin` is itself a
/// symlink are both recognised, and then cargo's default roots, which find a
/// copy reached only through a directory that root's `bin` points to.
/// Cargo's configuration files are not resolved (`install.root`, config
/// includes and relative paths, each with rules that vary by cargo version):
/// a root is only a candidate, so a wrong guess finds nothing rather than
/// crediting this install with a copy another install built.
pub(crate) fn cargo_bin_paths(
    entry: &CargoEntry,
    path_dirs: &[PathBuf],
    fs: &CargoLookup,
) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    for bin in &entry.bins {
        for dir in path_dirs {
            let mut start = dir.join(bin);
            let Some(mut real) = (fs.canonical)(&start) else {
                continue;
            };
            if let Some(target) = (fs.dispatch)(&real, bin) {
                let Some(resolved) = (fs.canonical)(&target) else {
                    continue;
                };
                start = target;
                real = resolved;
            }
            if found.contains(&real) {
                continue;
            }
            let recorded = candidate_roots(&start, &real, fs)
                .iter()
                .any(|root| root_owns(root, bin, &real, entry, fs));
            if recorded {
                found.push(real);
            }
        }
        // A default root's copy is the install's even where `$PATH` reaches it
        // only under another name, such as an alias symlinked to it.
        for root in fs.roots {
            let Some(real) = (fs.canonical)(&root.join("bin").join(bin)) else {
                continue;
            };
            if !found.contains(&real) && root_owns(root, bin, &real, entry, fs) {
                found.push(real);
            }
        }
    }
    found
}

/// Whether `root` holds `real` as its `bin/<bin>` and records it in its
/// `.crates.toml` as installed by `entry`.
fn root_owns(root: &Path, bin: &str, real: &Path, entry: &CargoEntry, fs: &CargoLookup) -> bool {
    (fs.canonical)(&root.join("bin").join(bin)).as_deref() == Some(real)
        && (fs.read)(&root.join(".crates.toml"))
            .is_some_and(|text| crates_toml_records(&text, entry, bin))
}

/// The install roots a copy at `start` may belong to: the directory above each
/// `bin` directory its symlink chain passes through, then above the `bin` it
/// finally resolves into.
fn candidate_roots(start: &Path, real: &Path, fs: &CargoLookup) -> Vec<PathBuf> {
    let root_of = |path: &Path| {
        path.parent()
            .filter(|parent| parent.file_name() == Some("bin".as_ref()))
            .and_then(Path::parent)
            .map(Path::to_path_buf)
    };
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut hop = start.to_path_buf();
    for _ in 0..MAX_SYMLINK_HOPS {
        roots.extend(root_of(&hop));
        let Some(next) = (fs.read_link)(&hop) else {
            break;
        };
        hop = match hop.parent() {
            Some(parent) if next.is_relative() => parent.join(next),
            _ => next,
        };
    }
    roots.extend(root_of(real));
    for root in fs.roots {
        if !roots.contains(root) {
            roots.push(root.clone());
        }
    }
    roots.dedup();
    roots
}

/// Whether a `.crates.toml` records `bin` as installed by `entry`'s package at
/// its version from its source. Its `[v1]` table keys an install as
/// `"<name> <version> (<source id>)"` and lists the executables it put in the
/// root's `bin`.
fn crates_toml_records(text: &str, entry: &CargoEntry, bin: &str) -> bool {
    let Ok(value) = toml::from_str::<toml::Value>(text) else {
        return false;
    };
    let Some(installs) = value.get("v1").and_then(toml::Value::as_table) else {
        return false;
    };
    installs.iter().any(|(key, bins)| {
        let mut words = key.splitn(3, ' ');
        words.next() == Some(entry.name.as_str())
            && words.next() == Some(entry.version.as_str())
            && words
                .next()
                .and_then(|source| source.strip_prefix('(')?.strip_suffix(')'))
                .is_some_and(|source| same_source(source, &entry.source))
            && bins
                .as_array()
                .is_some_and(|bins| bins.iter().any(|b| b.as_str() == Some(bin)))
    })
}

/// Whether a `.crates.toml` source id names the source `cargo install --list`
/// printed for an install. The list prints nothing for crates.io, the plain
/// directory for a path, `<url>#<short commit>` for git, and
/// ``registry `<index>` `` for an alternate registry, where the record keeps
/// `registry+<crates.io index>`, `path+file://<percent-encoded dir>`,
/// `git+<url>#<full commit>` and `registry+<index>` (a sparse index is
/// printed with its `sparse+` prefix, as it is recorded). A registry printed
/// by its name cannot be told from another, and matches nothing.
fn same_source(id: &str, source: &Source) -> bool {
    const CRATES_IO: [&str; 2] = [
        "registry+https://github.com/rust-lang/crates.io-index",
        "sparse+https://index.crates.io/",
    ];
    match source {
        Source::Registry => CRATES_IO.contains(&id),
        Source::Path(dir) => id
            .strip_prefix("path+file://")
            .and_then(|url| file_url_path(url, cfg!(windows)))
            .is_some_and(|recorded| Path::new(&recorded) == dir),
        Source::Foreign(printed) => match id.strip_prefix("git+") {
            Some(git) => match (git.rsplit_once('#'), printed.rsplit_once('#')) {
                (Some((url, commit)), Some((printed_url, short))) => {
                    url == printed_url && !short.is_empty() && commit.starts_with(short)
                }
                _ => false,
            },
            None => printed
                .strip_prefix("registry `")
                .and_then(|rest| rest.strip_suffix('`'))
                .is_some_and(|index| {
                    if index.starts_with("sparse+") {
                        id == index
                    } else {
                        index.contains("://") && id.strip_prefix("registry+") == Some(index)
                    }
                }),
        },
    }
}

/// The directory a `file://` URL names, given what follows the scheme, as
/// this system spells it: the decoded path on unix, and on Windows a drive
/// path (`/C:/a` is `C:\a`) or a share (`server/s` is `\\server\s`). `None` when
/// it is malformed or names no directory here.
fn file_url_path(url: &str, windows: bool) -> Option<String> {
    let path = percent_decode(url)?;
    if !windows {
        return path.starts_with('/').then_some(path);
    }
    let drive = path.as_bytes();
    if drive.len() >= 3
        && drive[0] == b'/'
        && drive[1].is_ascii_alphabetic()
        && drive[2] == b':'
        && matches!(drive.get(3), None | Some(b'/'))
    {
        return Some(path[1..].replace('/', "\\"));
    }
    if path.starts_with('/') || path.is_empty() {
        return None;
    }
    Some(format!(r"\\{}", path.replace('/', "\\")))
}

/// A percent-encoded URL path decoded to its text; `None` when malformed.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn probe_cargo(name: &str) -> Option<Install> {
    probe_cargo_all(&[name.to_string()]).into_iter().next()
}

/// Every cargo install naming one of `names`, in the order given.
///
/// One `cargo install --list` answers for the whole set. A workspace has as
/// many candidate package names as it has members, and asking once per name
/// would run the same command a dozen times to read the same output.
fn probe_cargo_all(names: &[String]) -> Vec<Install> {
    let Some((ok, stdout)) = capture("cargo", &["install", "--list"]) else {
        return Vec::new();
    };
    if !ok {
        return Vec::new();
    }
    let entries = parse_cargo_install_list(&stdout);
    let path_dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    let cargo_home = std::env::var_os("CARGO_HOME");
    let home_dir = cargo_home
        .clone()
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|home| home.join(".cargo")));
    let roots = default_roots(
        std::env::var_os("CARGO_INSTALL_ROOT"),
        home_dir
            .map(|dir| configured_roots(&dir, |path| std::fs::read_to_string(path).ok()))
            .unwrap_or_default(),
        cargo_home,
        dirs::home_dir(),
    );
    names
        .iter()
        .filter_map(|name| entries.iter().find(|e| &e.name == name))
        .map(|entry| {
            let bin_paths = cargo_bin_paths(
                entry,
                &path_dirs,
                &CargoLookup {
                    read: &|path| std::fs::read_to_string(path).ok(),
                    canonical: &canonical,
                    read_link: &|path| std::fs::read_link(path).ok(),
                    dispatch: &super::pathscan::mise_shim_target,
                    roots: &roots,
                },
            );
            Install {
                manager: Manager::Cargo,
                package: entry.name.clone(),
                version: entry.version.clone(),
                source: entry.source.clone(),
                bins: entry.bins.clone(),
                bin_paths,
                root: None,
            }
        })
        .collect()
}

// --- uv ---

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct UvEntry {
    pub name: String,
    pub version: String,
    pub root: Option<PathBuf>,
    pub bins: Vec<(String, PathBuf)>,
}

/// Parse `uv tool list --show-paths`:
///
/// ```text
/// rumdl v0.2.48 (/Users/ruben/.local/share/uv/tools/rumdl)
/// - rumdl (/Users/ruben/.local/bin/rumdl)
/// ```
pub(crate) fn parse_uv_tool_list(text: &str) -> Vec<UvEntry> {
    let mut entries: Vec<UvEntry> = Vec::new();
    for line in text.lines() {
        let line = line.trim_end();
        if line.trim().is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("- ") {
            let Some((name, path)) = split_trailing_path(rest) else {
                continue;
            };
            if let Some(entry) = entries.last_mut() {
                entry.bins.push((name.to_string(), PathBuf::from(path)));
            }
            continue;
        }
        let (head, root) = match split_trailing_path(line) {
            Some((head, path)) => (head, Some(PathBuf::from(path))),
            None => (line, None),
        };
        let Some((name, version)) = head.trim().rsplit_once(' ') else {
            continue;
        };
        let Some(version) = version.strip_prefix('v') else {
            continue;
        };
        entries.push(UvEntry {
            name: name.to_string(),
            version: version.to_string(),
            root,
            bins: Vec::new(),
        });
    }
    entries
}

/// Split `head (path)` into its head and the parenthesized path.
fn split_trailing_path(line: &str) -> Option<(&str, &str)> {
    let rest = line.trim_end().strip_suffix(')')?;
    let (head, path) = rest.rsplit_once(" (")?;
    Some((head, path))
}

/// PEP 503 normalization: lowercase, with runs of `-`, `_` and `.` collapsed to
/// a single `-`. `uv tool list` reports the normalized name, so `foo_bar` in
/// pyproject.toml appears as `foo-bar`.
pub(crate) fn normalize_pypi(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        if matches!(ch, '-' | '_' | '.') {
            if !out.ends_with('-') {
                out.push('-');
            }
        } else {
            out.extend(ch.to_lowercase());
        }
    }
    out
}

/// The uv tool installs of `names`, in the order named, from one
/// `uv tool list`. Names match as PEP 503 normalizes them.
fn probe_uv_all(names: &[String]) -> Vec<Install> {
    let Some((true, stdout)) = capture("uv", &["tool", "list", "--show-paths"]) else {
        return Vec::new();
    };
    let entries = parse_uv_tool_list(&stdout);
    names
        .iter()
        .filter_map(|name| {
            let wanted = normalize_pypi(name);
            entries.iter().find(|e| normalize_pypi(&e.name) == wanted)
        })
        .map(|entry| Install {
            manager: Manager::Uv,
            package: entry.name.clone(),
            version: entry.version.clone(),
            source: Source::Registry,
            bins: entry.bins.iter().map(|(n, _)| n.clone()).collect(),
            bin_paths: entry
                .bins
                .iter()
                .filter_map(|(_, p)| canonical(p))
                .collect(),
            root: entry.root.as_deref().and_then(canonical),
        })
        .collect()
}

// --- npm ---

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct NpmEntry {
    pub version: String,
    pub path: Option<PathBuf>,
    pub bins: Vec<String>,
}

/// Read one package out of `npm ls -g --depth=0 --json --long`. The `--long`
/// form is required: the short form carries versions but no `bin` map, and an
/// npm package's executable routinely has a different name than the package
/// (`@doist/todoist-cli` installs `td`).
pub(crate) fn parse_npm_global(json: &str, package: &str) -> Option<NpmEntry> {
    let root: serde_json::Value = serde_json::from_str(json).ok()?;
    let entry = root.get("dependencies")?.get(package)?;
    let version = entry.get("version")?.as_str()?.to_string();
    let path = entry
        .get("path")
        .and_then(|p| p.as_str())
        .map(PathBuf::from);
    // `bin` is a map of executable name to script, or a bare string, which
    // names one executable after the package itself.
    let bins = match entry.get("bin") {
        Some(serde_json::Value::Object(map)) => map.keys().cloned().collect(),
        Some(serde_json::Value::String(_)) => {
            vec![package.rsplit('/').next().unwrap_or(package).to_string()]
        }
        _ => Vec::new(),
    };
    Some(NpmEntry {
        version,
        path,
        bins,
    })
}

fn probe_npm(name: &str) -> Option<Install> {
    // `npm ls` exits non-zero when any global package is extraneous or has an
    // unmet peer dependency, while still printing the full tree. The exit
    // status says nothing about our package, so only the JSON is read.
    let (_, stdout) = capture("npm", &["ls", "-g", "--depth=0", "--json", "--long"])?;
    let entry = parse_npm_global(&stdout, name)?;
    Some(Install {
        manager: Manager::Npm,
        package: name.to_string(),
        version: entry.version,
        source: Source::Registry,
        bins: entry.bins,
        bin_paths: Vec::new(),
        root: entry.path.as_deref().and_then(canonical),
    })
}

// --- brew ---

/// Read the versions of `formula` out of `brew list --versions <formula>`,
/// whose line is the formula name followed by every installed version.
pub(crate) fn parse_brew_versions(text: &str, formula: &str) -> Option<Vec<String>> {
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        if fields.next() != Some(formula) {
            continue;
        }
        let versions: Vec<String> = fields.map(str::to_string).collect();
        if !versions.is_empty() {
            return Some(versions);
        }
    }
    None
}

/// The version component of a canonical keg path, `.../Cellar/<formula>/<version>`.
pub(crate) fn parse_cellar_version(path: &Path, formula: &str) -> Option<String> {
    let version = path.file_name()?.to_str()?;
    let parent = path.parent()?.file_name()?.to_str()?;
    if parent != formula {
        return None;
    }
    Some(version.to_string())
}

/// The version of the Homebrew keg a path lives in, from the layout Homebrew
/// itself creates: `<prefix>/Cellar/<formula>/<version>/...`.
///
/// This is the same fact the brew probe reads, so it gives a definite owner for
/// a file no probed manager claims. It says nothing about which formula the
/// project publishes, so a copy identified this way is reported, never upgraded.
pub(crate) fn brew_keg_version(path: &Path) -> Option<String> {
    let parts: Vec<&str> = path.iter().filter_map(|p| p.to_str()).collect();
    parts
        .windows(3)
        // A keg directory is always a version, so a path merely passing through
        // some other directory named Cellar is not mistaken for one.
        .find(|w| w[0] == "Cellar" && w[2].starts_with(|c: char| c.is_ascii_digit()))
        .map(|w| w[2].to_string())
}

fn probe_brew(formulas: &[String]) -> Option<Install> {
    for formula in formulas {
        let (ok, stdout) = capture("brew", &["list", "--versions", formula])?;
        if !ok {
            continue;
        }
        let Some(versions) = parse_brew_versions(&stdout, formula) else {
            continue;
        };
        // Several kegs can be installed at once; the linked one is what PATH
        // reaches, and `brew --prefix` points at exactly that keg.
        let keg = capture("brew", &["--prefix", formula])
            .filter(|(ok, _)| *ok)
            .and_then(|(_, out)| canonical(Path::new(out.trim())));
        let version = keg
            .as_deref()
            .and_then(|k| parse_cellar_version(k, formula))
            .unwrap_or_else(|| versions[0].clone());
        let bins = keg
            .as_ref()
            .map(|keg| read_bin_names(&keg.join("bin")))
            .unwrap_or_default();
        let bin_paths = keg
            .as_ref()
            .map(|keg| {
                bins.iter()
                    .filter_map(|bin| canonical(&keg.join("bin").join(bin)))
                    .collect()
            })
            .unwrap_or_default();
        return Some(Install {
            manager: Manager::Brew,
            package: formula.clone(),
            version,
            source: Source::Registry,
            bins,
            bin_paths,
            root: keg,
        });
    }
    None
}

fn read_bin_names(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

/// Probe one manager for an install of `package`.
pub fn probe(manager: Manager, package: &Package) -> Option<Install> {
    match (manager, package) {
        (Manager::Cargo, Package::Named(name)) => probe_cargo(name),
        (Manager::Uv, Package::Named(name)) => {
            probe_uv_all(std::slice::from_ref(name)).into_iter().next()
        }
        (Manager::Npm, Package::Named(name)) => probe_npm(name),
        (Manager::Brew, Package::Candidates(formulas)) => probe_brew(formulas),
        // First match, as with Homebrew's formulas: a candidate list is ordered
        // by preference, so the last one is nobody's idea of the answer.
        (Manager::Cargo, Package::Candidates(names)) => probe_cargo_all(names).into_iter().next(),
        (Manager::Uv, Package::Candidates(names)) => probe_uv_all(names).into_iter().next(),
        _ => None,
    }
}

/// Every install one manager holds of this project's packages.
///
/// Cargo and uv can hold more than one: a workspace publishes several binaries
/// from a single repository, and a release can publish several Python
/// distributions, each its own install to keep current.
pub fn probe_all(manager: Manager, package: &Package) -> Vec<Install> {
    match (manager, package) {
        (Manager::Cargo, Package::Candidates(names)) => probe_cargo_all(names),
        (Manager::Uv, Package::Candidates(names)) => probe_uv_all(names),
        _ => probe(manager, package).into_iter().collect(),
    }
}

/// Re-read what a manager holds after installing.
///
/// Asked by the name the manager itself reported rather than the candidate list
/// the run started from: a candidate list can name a dozen packages, and what
/// matters here is the state of the one just installed. Homebrew is probed by
/// formula candidates rather than by package name, so its single name is passed
/// back in the form its probe accepts.
pub fn reprobe(install: &Install) -> Option<Install> {
    let package = match install.manager {
        Manager::Brew => Package::Candidates(vec![install.package.clone()]),
        _ => Package::Named(install.package.clone()),
    };
    probe(install.manager, &package)
}

/// What a manager should be asked about: one exact name, or a list of names.
/// For Homebrew the list is ordered formula candidates, of which the first
/// installed one is the install; for cargo and uv every listed package is its
/// own install.
pub enum Package {
    Named(String),
    Candidates(Vec<String>),
}

/// The commands that bring `install` to `version`, in order.
pub(crate) fn install_commands(install: &Install, version: &str) -> Vec<Vec<String>> {
    let package = &install.package;
    match (install.manager, &install.source) {
        (Manager::Cargo, Source::Path(path)) => vec![vec![
            "cargo".into(),
            "install".into(),
            "--path".into(),
            path.display().to_string(),
            "--force".into(),
        ]],
        (Manager::Cargo, _) => vec![vec![
            "cargo".into(),
            "install".into(),
            format!("{package}@{version}"),
            "--force".into(),
        ]],
        // A pinned reinstall with a fresh index is the only uv form that is
        // deterministic: `uv tool upgrade` has no `--refresh` and reports
        // nothing to upgrade against a cached index.
        (Manager::Uv, _) => vec![vec![
            "uv".into(),
            "tool".into(),
            "install".into(),
            format!("{package}=={version}"),
            "--reinstall".into(),
            "--refresh".into(),
        ]],
        (Manager::Npm, _) => vec![vec![
            "npm".into(),
            "install".into(),
            "-g".into(),
            format!("{package}@{version}"),
        ]],
        // Homebrew cannot install an arbitrary version, and `brew upgrade` sees
        // only what the local tap clone holds, so the tap is refreshed first.
        (Manager::Brew, _) => vec![
            vec!["brew".into(), "update".into()],
            vec!["brew".into(), "upgrade".into(), package.clone()],
        ],
    }
}

/// The same install with every local cache bypassed, for one retry after a
/// failure the index says should not have happened. None where the manager has
/// no such form, so nothing is ever retried blindly.
///
/// cargo updates its registry index on every `cargo install`, and brew's own
/// first command is `brew update`, so neither has a stale local view left to
/// bypass. uv and npm both cache index metadata with a lifetime, which is the
/// one explanation for "the index has this version but the install could not
/// resolve it" that a second attempt can settle.
pub(crate) fn retry_commands(install: &Install, version: &str) -> Option<Vec<Vec<String>>> {
    let bypass = match install.manager {
        Manager::Uv => "--no-cache",
        Manager::Npm => "--prefer-online",
        Manager::Cargo | Manager::Brew => return None,
    };
    // Derived from the planned install rather than written out again, so the
    // retry cannot drift into being a different command.
    let mut commands = install_commands(install, version);
    for argv in &mut commands {
        argv.push(bypass.to_string());
    }
    Some(commands)
}

/// Run one install command, letting it write to the terminal as it works.
/// Stdout is suppressed under JSON output so the structured report stays the
/// only thing on stdout.
pub(crate) fn execute(argv: &[String], quiet_stdout: bool) -> Result<()> {
    let (program, args) = argv
        .split_first()
        .ok_or_else(|| Error::Other("empty install command".to_string()))?;
    let mut command = Command::new(program);
    command.args(args);
    if quiet_stdout {
        command.stdout(std::process::Stdio::null());
    }
    let status = command
        .status()
        .map_err(|e| Error::Other(format!("{program}: {e}")))?;
    if status.success() {
        return Ok(());
    }
    Err(Error::Other(format!(
        "{} exited with {}",
        argv.join(" "),
        status.code().unwrap_or(-1)
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_list_reads_registry_path_and_git_installs() {
        let text = "\
agentgauge v0.1.0 (/Users/ruben/Projects/agentgauge/host):
    agentgauge
apkeep v0.18.0:
    apkeep
bwbackup v0.1.0 (https://github.com/snoyberg/bwbackup#9e3bc12f):
    bwbackup
cargo-edit v0.13.2:
    cargo-add
    cargo-rm
";
        let entries = parse_cargo_install_list(text);
        assert_eq!(entries.len(), 4);
        assert_eq!(
            entries[0].source,
            Source::Path(PathBuf::from("/Users/ruben/Projects/agentgauge/host"))
        );
        assert_eq!(entries[1].name, "apkeep");
        assert_eq!(entries[1].version, "0.18.0");
        assert_eq!(entries[1].source, Source::Registry);
        assert!(matches!(entries[2].source, Source::Foreign(_)));
        assert_eq!(entries[3].bins, vec!["cargo-add", "cargo-rm"]);
    }

    #[test]
    fn cargo_list_does_not_match_a_name_prefix() {
        let text = "rumdl-core v1.0.0:\n    rumdl-core\n";
        let entries = parse_cargo_install_list(text);
        assert!(
            !entries.iter().any(|e| e.name == "rumdl"),
            "'rumdl' must not match the 'rumdl-core' entry"
        );
    }

    #[test]
    fn cargo_list_of_an_empty_machine_is_empty() {
        assert!(parse_cargo_install_list("").is_empty());
    }

    /// A filesystem of symlinks and files for `cargo_bin_paths`: `links` maps a
    /// path to what it points at (absolute, or relative to the link's
    /// directory), `files` are the regular files and
    /// their text, and `shims` maps a mise binary's path to the target it
    /// dispatches every name to.
    struct FakeFs {
        links: Vec<(&'static str, &'static str)>,
        files: Vec<(&'static str, String)>,
        shims: Vec<(&'static str, &'static str)>,
    }

    impl FakeFs {
        /// Resolve every symlink in `path`, component by component.
        fn canonical(&self, path: &Path) -> Option<PathBuf> {
            let mut out = PathBuf::from("/");
            let mut pending: Vec<PathBuf> = path
                .components()
                .skip(1)
                .map(|c| PathBuf::from(c.as_os_str()))
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            let mut hops = 0;
            while let Some(part) = pending.pop() {
                if part == Path::new("..") {
                    out.pop();
                    continue;
                }
                let next = out.join(&part);
                if let Some((_, to)) = self.links.iter().find(|(from, _)| Path::new(from) == next) {
                    hops += 1;
                    if hops > 40 {
                        return None;
                    }
                    let to = Path::new(to);
                    pending.extend(
                        to.components()
                            .skip(usize::from(to.is_absolute()))
                            .map(|c| PathBuf::from(c.as_os_str()))
                            .collect::<Vec<_>>()
                            .into_iter()
                            .rev(),
                    );
                    if to.is_absolute() {
                        out = PathBuf::from("/");
                    }
                } else {
                    out = next;
                }
            }
            let is_file = self.files.iter().any(|(f, _)| Path::new(f) == out);
            let is_dir = self
                .files
                .iter()
                .any(|(f, _)| Path::new(f).starts_with(&out) && Path::new(f) != out);
            (is_file || is_dir).then_some(out)
        }

        fn lookup(&self) -> CargoLookup<'_> {
            CargoLookup {
                read: Box::leak(Box::new(|path: &Path| {
                    let real = self.canonical(path)?;
                    self.files
                        .iter()
                        .find(|(f, _)| Path::new(f) == real)
                        .map(|(_, text)| text.clone())
                })),
                canonical: Box::leak(Box::new(|path: &Path| self.canonical(path))),
                read_link: Box::leak(Box::new(|path: &Path| {
                    self.links
                        .iter()
                        .find(|(from, _)| Path::new(from) == path)
                        .map(|(_, to)| PathBuf::from(to))
                })),
                dispatch: Box::leak(Box::new(|real: &Path, _name: &str| {
                    self.shims
                        .iter()
                        .find(|(mise, _)| Path::new(mise) == real)
                        .map(|(_, to)| PathBuf::from(to))
                })),
                roots: &[],
            }
        }

        fn found(&self, entry: &CargoEntry, dirs: &[&str]) -> Vec<PathBuf> {
            self.found_with_roots(entry, dirs, &[])
        }

        /// What is found with `roots` as cargo's default install roots.
        fn found_with_roots(
            &self,
            entry: &CargoEntry,
            dirs: &[&str],
            roots: &[&str],
        ) -> Vec<PathBuf> {
            let dirs: Vec<PathBuf> = dirs.iter().map(PathBuf::from).collect();
            let roots: Vec<PathBuf> = roots.iter().map(PathBuf::from).collect();
            let lookup = CargoLookup {
                roots: &roots,
                ..self.lookup()
            };
            cargo_bin_paths(entry, &dirs, &lookup)
        }
    }

    fn demo(source: Source) -> CargoEntry {
        CargoEntry {
            name: "demo".to_string(),
            version: "0.3.1".to_string(),
            source,
            bins: vec!["demo".to_string()],
        }
    }

    const CRATES_IO: &str = "registry+https://github.com/rust-lang/crates.io-index";

    fn record(key: &str, bin: &str) -> String {
        format!("[v1]\n\"{key}\" = [\"{bin}\"]\n")
    }

    #[test]
    fn a_path_copy_is_cargos_when_its_roots_install_record_lists_it() {
        let fs = FakeFs {
            links: vec![
                ("/home/u/bin/demo", "/opt/a/bin/demo"),
                ("/a", "/opt/a/bin"),
                ("/old", "/opt/old/bin"),
                ("/other", "/opt/other/bin"),
                ("/nobin", "/opt/nobin/bin"),
                // Not in a `bin` directory, though `/opt/flat` records it:
                // cargo never installs one there.
                ("/flat/demo", "/opt/flat/lib/demo"),
                // Renamed on the way: not the file the root's `bin/demo` is.
                ("/renamed/demo", "/opt/a/bin/demo-old"),
            ],
            files: vec![
                ("/opt/a/bin/demo", String::new()),
                ("/opt/a/bin/demo-old", String::new()),
                (
                    "/opt/a/.crates.toml",
                    record(&format!("demo 0.3.1 ({CRATES_IO})"), "demo"),
                ),
                ("/opt/old/bin/demo", String::new()),
                (
                    "/opt/old/.crates.toml",
                    record(&format!("demo 0.3.0 ({CRATES_IO})"), "demo"),
                ),
                ("/opt/other/bin/demo", String::new()),
                (
                    "/opt/other/.crates.toml",
                    record(&format!("other 0.3.1 ({CRATES_IO})"), "demo"),
                ),
                ("/opt/nobin/bin/demo", String::new()),
                (
                    "/opt/nobin/.crates.toml",
                    record(&format!("demo 0.3.1 ({CRATES_IO})"), "democtl"),
                ),
                ("/opt/flat/lib/demo", String::new()),
                (
                    "/opt/flat/.crates.toml",
                    record(&format!("demo 0.3.1 ({CRATES_IO})"), "demo"),
                ),
            ],
            shims: vec![],
        };
        let entry = demo(Source::Registry);
        // A symlink into the root and the root's own copy are one executable.
        assert_eq!(
            fs.found(&entry, &["/home/u/bin", "/a"]),
            vec![PathBuf::from("/opt/a/bin/demo")]
        );
        // Through a linked directory, only the resolved file is in a `bin`.
        assert_eq!(
            fs.found(&entry, &["/a"]),
            vec![PathBuf::from("/opt/a/bin/demo")]
        );
        for dir in ["/old", "/other", "/nobin", "/flat", "/renamed", "/missing"] {
            assert_eq!(fs.found(&entry, &[dir]), Vec::<PathBuf>::new(), "{dir}");
        }
    }

    #[test]
    fn a_copy_built_from_another_source_is_not_this_installs() {
        let git = "git+https://github.com/u/demo#9e3bc12fbfaadc3fd39214cf11d09829937f85b1";
        let fs = FakeFs {
            links: vec![],
            files: vec![
                ("/reg/bin/demo", String::new()),
                (
                    "/reg/.crates.toml",
                    record(&format!("demo 0.3.1 ({CRATES_IO})"), "demo"),
                ),
                ("/git/bin/demo", String::new()),
                (
                    "/git/.crates.toml",
                    record(&format!("demo 0.3.1 ({git})"), "demo"),
                ),
                ("/src/bin/demo", String::new()),
                (
                    "/src/.crates.toml",
                    record("demo 0.3.1 (path+file:///Users/u/my%20demo)", "demo"),
                ),
            ],
            shims: vec![],
        };
        let all = ["/reg/bin", "/git/bin", "/src/bin"];
        assert_eq!(
            fs.found(&demo(Source::Registry), &all),
            vec![PathBuf::from("/reg/bin/demo")]
        );
        assert_eq!(
            fs.found(
                &demo(Source::Foreign(
                    "https://github.com/u/demo#9e3bc12f".to_string()
                )),
                &all
            ),
            vec![PathBuf::from("/git/bin/demo")]
        );
        assert_eq!(
            fs.found(
                &demo(Source::Foreign(
                    "https://github.com/u/demo#0000000f".to_string()
                )),
                &all
            ),
            Vec::<PathBuf>::new(),
            "another commit of the same repository"
        );
        assert_eq!(
            fs.found(&demo(Source::Path(PathBuf::from("/Users/u/my demo"))), &all),
            vec![PathBuf::from("/src/bin/demo")]
        );
        assert_eq!(
            fs.found(&demo(Source::Path(PathBuf::from("/Users/u/other"))), &all),
            Vec::<PathBuf>::new()
        );
    }

    #[test]
    fn a_root_whose_bin_is_a_symlink_is_still_that_roots() {
        let fs = FakeFs {
            // `<root>/bin` points at a shared directory, which has no record of
            // its own; the record stays in the configured root.
            links: vec![("/home/u/.cargo/bin", "/home/u/.local/bin")],
            files: vec![
                ("/home/u/.local/bin/demo", String::new()),
                (
                    "/home/u/.cargo/.crates.toml",
                    record(&format!("demo 0.3.1 ({CRATES_IO})"), "demo"),
                ),
            ],
            shims: vec![],
        };
        let entry = demo(Source::Registry);
        let real = vec![PathBuf::from("/home/u/.local/bin/demo")];
        assert_eq!(fs.found(&entry, &["/home/u/.cargo/bin"]), real);
        // Reached through the shared directory, only cargo's default root
        // leads back to the record.
        assert_eq!(
            fs.found(&entry, &["/home/u/.local/bin"]),
            Vec::<PathBuf>::new()
        );
        assert_eq!(
            fs.found_with_roots(&entry, &["/home/u/.local/bin"], &["/home/u/.cargo"]),
            real
        );
        // A default root whose `bin` holds another file is not this copy's,
        // whatever it records.
        assert_eq!(
            fs.found_with_roots(&entry, &["/home/u/.local/bin"], &["/home/u/other"]),
            Vec::<PathBuf>::new()
        );
    }

    #[test]
    fn a_default_root_must_hold_the_copy_and_record_it() {
        let fs = FakeFs {
            links: vec![],
            files: vec![
                ("/home/u/.local/bin/demo", String::new()),
                ("/home/u/.cargo/bin/demo", String::new()),
                (
                    "/home/u/.cargo/.crates.toml",
                    record(&format!("demo 0.3.1 ({CRATES_IO})"), "demo"),
                ),
                ("/opt/tools/bin/other", String::new()),
                (
                    "/opt/tools/.crates.toml",
                    record(&format!("demo 0.3.1 ({CRATES_IO})"), "demo"),
                ),
            ],
            shims: vec![],
        };
        let entry = demo(Source::Registry);
        // A hand-placed copy beside, not in, the root that records the package
        // is not credited; the root's own copy is, though no PATH entry has it.
        assert_eq!(
            fs.found_with_roots(
                &entry,
                &["/home/u/.local/bin"],
                &["/home/u/.cargo", "/opt/tools"]
            ),
            vec![PathBuf::from("/home/u/.cargo/bin/demo")]
        );
        // The root's own copy is found once, however many ways lead to it.
        assert_eq!(
            fs.found_with_roots(&entry, &["/home/u/.cargo/bin"], &["/home/u/.cargo"]),
            vec![PathBuf::from("/home/u/.cargo/bin/demo")]
        );
    }

    // Rooted paths without a drive are not absolute on Windows.
    #[cfg(unix)]
    #[test]
    fn cargos_default_roots_come_from_its_environment() {
        let os = |s: &str| Some(std::ffi::OsString::from(s));
        assert_eq!(
            default_roots(
                os("/opt/root"),
                vec![PathBuf::from("/opt/configured")],
                os("/opt/home"),
                Some(PathBuf::from("/home/u"))
            ),
            vec![
                PathBuf::from("/opt/root"),
                PathBuf::from("/opt/configured"),
                PathBuf::from("/opt/home"),
                PathBuf::from("/home/u/.cargo"),
            ]
        );
        assert_eq!(
            default_roots(
                None,
                Vec::new(),
                os("/home/u/.cargo"),
                Some(PathBuf::from("/home/u"))
            ),
            vec![PathBuf::from("/home/u/.cargo")]
        );
        // A relative root depends on where cargo ran, so it is no candidate.
        assert_eq!(
            default_roots(
                os("rel/root"),
                vec![PathBuf::from("rel/configured")],
                None,
                None
            ),
            Vec::<PathBuf>::new()
        );
    }

    #[test]
    fn the_configured_install_roots_are_read_from_cargos_config() {
        let home = Path::new("cargo-home");
        let files = |found: &'static [(&'static str, &'static str)]| {
            move |path: &Path| {
                found
                    .iter()
                    .find(|(name, _)| path == home.join(name))
                    .map(|(_, text)| text.to_string())
            }
        };
        assert_eq!(
            configured_roots(
                home,
                files(&[("config.toml", "[install]\nroot = \"/opt/tools\"\n")])
            ),
            vec![PathBuf::from("/opt/tools")]
        );
        // Cargo reads the older `config` when both exist; both roots are kept.
        assert_eq!(
            configured_roots(
                home,
                files(&[
                    ("config.toml", "[install]\nroot = \"/opt/tools\"\n"),
                    ("config", "[install]\nroot = \"/opt/old\"\n"),
                ])
            ),
            vec![PathBuf::from("/opt/old"), PathBuf::from("/opt/tools")]
        );
        // A config naming no root, or none at all, configures nothing.
        assert_eq!(
            configured_roots(home, files(&[("config.toml", "[build]\njobs = 2\n")])),
            Vec::<PathBuf>::new()
        );
        assert_eq!(configured_roots(home, files(&[])), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_default_roots_copy_reached_only_through_an_alias_is_the_installs() {
        // PATH holds only `tool`, a symlink to the `tool-cli` the install put
        // in its root; the name `tool-cli` is on no PATH directory.
        let fs = FakeFs {
            links: vec![("/home/u/bin/tool", "/home/u/.cargo/bin/tool-cli")],
            files: vec![
                ("/home/u/.cargo/bin/tool-cli", String::new()),
                (
                    "/home/u/.cargo/.crates.toml",
                    record(&format!("demo 0.3.1 ({CRATES_IO})"), "tool-cli"),
                ),
            ],
            shims: vec![],
        };
        let entry = CargoEntry {
            bins: vec!["tool-cli".to_string()],
            ..demo(Source::Registry)
        };
        assert_eq!(
            fs.found_with_roots(&entry, &["/home/u/bin"], &["/home/u/.cargo"]),
            vec![PathBuf::from("/home/u/.cargo/bin/tool-cli")]
        );
        // Negative control: a root that does not record it owns nothing.
        let other = CargoEntry {
            version: "0.3.0".to_string(),
            ..entry
        };
        assert_eq!(
            fs.found_with_roots(&other, &["/home/u/bin"], &["/home/u/.cargo"]),
            Vec::<PathBuf>::new()
        );
    }

    #[test]
    fn a_configured_root_whose_bin_is_shared_owns_the_copy_in_it() {
        // The shared directory alone is on PATH, and neither it nor the copy
        // leads back to the configured root: only the root itself does.
        let fs = FakeFs {
            links: vec![("/opt/tools/bin", "/srv/shared")],
            files: vec![
                ("/srv/shared/demo", String::new()),
                (
                    "/opt/tools/.crates.toml",
                    record(&format!("demo 0.3.1 ({CRATES_IO})"), "demo"),
                ),
            ],
            shims: vec![],
        };
        let entry = demo(Source::Registry);
        assert_eq!(
            fs.found_with_roots(&entry, &["/srv/shared"], &["/opt/tools"]),
            vec![PathBuf::from("/srv/shared/demo")]
        );
        // Negative control: without the configured root it is no one's.
        assert_eq!(
            fs.found_with_roots(&entry, &["/srv/shared"], &["/home/u/.cargo"]),
            Vec::<PathBuf>::new()
        );
    }

    #[test]
    fn a_link_into_a_root_whose_bin_is_a_symlink_is_still_that_roots() {
        let fs = FakeFs {
            links: vec![
                ("/home/u/.cargo/bin", "/home/u/.local/bin"),
                // Only the hop names the root: the file resolves into the
                // shared directory, which has no record.
                ("/usr/local/bin/demo", "/home/u/.cargo/bin/demo"),
                ("/home/u/rel/demo", "../.cargo/bin/demo"),
            ],
            files: vec![
                ("/home/u/.local/bin/demo", String::new()),
                (
                    "/home/u/.cargo/.crates.toml",
                    record(&format!("demo 0.3.1 ({CRATES_IO})"), "demo"),
                ),
            ],
            shims: vec![],
        };
        let entry = demo(Source::Registry);
        let real = vec![PathBuf::from("/home/u/.local/bin/demo")];
        assert_eq!(fs.found(&entry, &["/usr/local/bin"]), real);
        assert_eq!(fs.found(&entry, &["/home/u/rel"]), real);
    }

    #[test]
    fn the_target_of_a_mise_shim_is_checked_not_the_shim() {
        let fs = FakeFs {
            links: vec![("/home/u/mise/shims/demo", "/opt/mise/bin/mise")],
            files: vec![
                ("/opt/mise/bin/mise", String::new()),
                // mise's own root would record nothing of this package.
                ("/home/u/.cargo/bin/demo", String::new()),
                (
                    "/home/u/.cargo/.crates.toml",
                    record(&format!("demo 0.3.1 ({CRATES_IO})"), "demo"),
                ),
            ],
            shims: vec![("/opt/mise/bin/mise", "/home/u/.cargo/bin/demo")],
        };
        assert_eq!(
            fs.found(&demo(Source::Registry), &["/home/u/mise/shims"]),
            vec![PathBuf::from("/home/u/.cargo/bin/demo")]
        );
        // Negative control: a shim that hands off to nothing is no one's.
        let idle = FakeFs {
            shims: vec![],
            ..fs
        };
        assert_eq!(
            idle.found(&demo(Source::Registry), &["/home/u/mise/shims"]),
            Vec::<PathBuf>::new()
        );
    }

    #[test]
    fn a_crates_toml_records_an_install_by_name_version_source_and_executable() {
        let text = "[v1]\n\"demo 0.3.1 (path+file:///src/demo)\" = [\"demo\", \"democtl\"]\n";
        let at = |name: &str, version: &str, dir: &str| CargoEntry {
            name: name.to_string(),
            version: version.to_string(),
            source: Source::Path(PathBuf::from(dir)),
            bins: Vec::new(),
        };
        assert!(crates_toml_records(
            text,
            &at("demo", "0.3.1", "/src/demo"),
            "democtl"
        ));
        assert!(!crates_toml_records(
            text,
            &at("demo", "0.3.10", "/src/demo"),
            "demo"
        ));
        assert!(!crates_toml_records(
            text,
            &at("dem", "0.3.1", "/src/demo"),
            "demo"
        ));
        assert!(!crates_toml_records(
            text,
            &at("demo", "0.3.1", "/src/demo"),
            "demo-cli"
        ));
        assert!(!crates_toml_records(
            text,
            &at("demo", "0.3.1", "/src/other"),
            "demo"
        ));
        assert!(!crates_toml_records(
            "not toml [",
            &at("demo", "0.3.1", "/src/demo"),
            "demo"
        ));
        assert!(!crates_toml_records(
            "[v2]\n",
            &at("demo", "0.3.1", "/src/demo"),
            "demo"
        ));
    }

    #[test]
    fn source_ids_match_the_source_the_install_list_prints() {
        let git =
            "git+https://github.com/u/demo?branch=main#9e3bc12fbfaadc3fd39214cf11d09829937f85b1";
        let foreign = |s: &str| Source::Foreign(s.to_string());
        assert!(same_source(CRATES_IO, &Source::Registry));
        assert!(same_source(
            "sparse+https://index.crates.io/",
            &Source::Registry
        ));
        assert!(!same_source(git, &Source::Registry));
        assert!(!same_source(
            "registry+https://my.example/index",
            &Source::Registry
        ));
        assert!(same_source(
            git,
            &foreign("https://github.com/u/demo?branch=main#9e3bc12f")
        ));
        assert!(!same_source(
            git,
            &foreign("https://github.com/u/demo#9e3bc12f")
        ));
        assert!(!same_source(
            git,
            &foreign("https://github.com/u/demo?branch=main#")
        ));
        // An alternate registry is printed by its index URL, a sparse one
        // with its prefix, as `cargo install --list` prints them.
        let alt = foreign("registry `https://my.example/index`");
        assert!(same_source("registry+https://my.example/index", &alt));
        assert!(!same_source("registry+https://other.example/index", &alt));
        assert!(!same_source("sparse+https://my.example/index", &alt));
        assert!(!same_source(CRATES_IO, &alt));
        let sparse = foreign("registry `sparse+https://alt.example/api/`");
        assert!(same_source("sparse+https://alt.example/api/", &sparse));
        assert!(!same_source("registry+https://alt.example/api/", &sparse));
        // A registry printed by name names no index, so no record is its.
        assert!(!same_source(
            "registry+https://my.example/index",
            &foreign("registry `mine`")
        ));
        assert!(!same_source(CRATES_IO, &foreign("registry `mine`")));
        // A git install, printed with its commit, is not a registry's.
        assert!(!same_source(
            "registry+https://my.example/index",
            &foreign("https://github.com/u/demo#9e3bc12f")
        ));
        assert!(!same_source(
            "path+file:///src/demo",
            &foreign("registry `file:///src/demo`")
        ));
        // A rooted path without a drive is local only where paths have no drives.
        #[cfg(unix)]
        assert!(same_source(
            "path+file:///a%20b/c",
            &Source::Path(PathBuf::from("/a b/c"))
        ));
        assert!(!same_source(
            "path+file:///a%2",
            &Source::Path(PathBuf::from("/a%2"))
        ));
    }

    #[test]
    fn a_path_source_is_read_as_this_systems_directory() {
        assert!(is_absolute_dir("/src/demo", false));
        assert!(!is_absolute_dir(r"C:\src\demo", false));
        assert!(is_absolute_dir(r"C:\src\demo", true));
        assert!(is_absolute_dir("c:/src/demo", true));
        assert!(is_absolute_dir(r"\\server\share\demo", true));
        assert!(!is_absolute_dir(
            "registry `https://my.example/index`",
            true
        ));
        assert!(!is_absolute_dir("https://github.com/u/demo#9e3bc12f", true));
        assert!(!is_absolute_dir("C:", true));

        assert_eq!(file_url_path("/a%20b/c", false).as_deref(), Some("/a b/c"));
        assert_eq!(file_url_path("server/share", false), None);
        assert_eq!(
            file_url_path("/C:/Users/u/my%20demo", true).as_deref(),
            Some(r"C:\Users\u\my demo")
        );
        assert_eq!(file_url_path("/C:", true).as_deref(), Some("C:"));
        assert_eq!(
            file_url_path("server/share/demo", true).as_deref(),
            Some(r"\\server\share\demo")
        );
        assert_eq!(file_url_path("/src/demo", true), None);
        assert_eq!(file_url_path("/C:x", true), None);
    }

    #[test]
    fn uv_tool_list_reads_versions_and_executable_paths() {
        let text = "\
rumdl v0.2.48 (/Users/ruben/.local/share/uv/tools/rumdl)
- rumdl (/Users/ruben/.local/bin/rumdl)
esptool v5.1.0 (/Users/ruben/.local/share/uv/tools/esptool)
- espefuse (/Users/ruben/.local/bin/espefuse)
- esptool (/Users/ruben/.local/bin/esptool)
";
        let entries = parse_uv_tool_list(text);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "rumdl");
        assert_eq!(entries[0].version, "0.2.48");
        assert_eq!(
            entries[0].root,
            Some(PathBuf::from("/Users/ruben/.local/share/uv/tools/rumdl"))
        );
        assert_eq!(
            entries[0].bins,
            vec![(
                "rumdl".to_string(),
                PathBuf::from("/Users/ruben/.local/bin/rumdl")
            )]
        );
        assert_eq!(entries[1].bins.len(), 2);
    }

    #[test]
    fn pypi_names_normalize_to_one_spelling() {
        assert_eq!(normalize_pypi("Foo_Bar"), "foo-bar");
        assert_eq!(normalize_pypi("foo.bar"), "foo-bar");
        assert_eq!(normalize_pypi("foo--bar"), "foo-bar");
        assert_eq!(normalize_pypi("rumdl"), "rumdl");
        assert_ne!(normalize_pypi("foo-bar"), normalize_pypi("foobar"));
    }

    #[test]
    fn npm_global_reads_bin_names_that_differ_from_the_package() {
        let json = r#"{
          "name": "lib",
          "dependencies": {
            "@doist/todoist-cli": {
              "version": "1.62.1",
              "path": "/opt/homebrew/lib/node_modules/@doist/todoist-cli",
              "bin": {"td": "dist/index.js"}
            },
            "eslint": {"version": "9.37.0", "extraneous": true, "bin": {"eslint": "bin/eslint.js"}}
          }
        }"#;
        let entry = parse_npm_global(json, "@doist/todoist-cli").expect("package present");
        assert_eq!(entry.version, "1.62.1");
        assert_eq!(entry.bins, vec!["td"]);
        assert_eq!(
            entry.path,
            Some(PathBuf::from(
                "/opt/homebrew/lib/node_modules/@doist/todoist-cli"
            ))
        );
        // An extraneous entry is what makes `npm ls` exit non-zero; the tree is
        // still complete and still readable.
        assert_eq!(parse_npm_global(json, "eslint").unwrap().version, "9.37.0");
        assert!(parse_npm_global(json, "not-installed").is_none());
    }

    #[test]
    fn npm_string_bin_names_the_executable_after_the_package() {
        let json = r#"{"dependencies": {"@scope/tool": {"version": "1.0.0", "bin": "cli.js"}}}"#;
        let entry = parse_npm_global(json, "@scope/tool").unwrap();
        assert_eq!(entry.bins, vec!["tool"]);
    }

    #[test]
    fn brew_versions_reads_the_named_formula_only() {
        assert_eq!(
            parse_brew_versions("rumdl 0.2.42\n", "rumdl"),
            Some(vec!["0.2.42".to_string()])
        );
        assert_eq!(
            parse_brew_versions("rumdl 0.2.42 0.2.41\n", "rumdl"),
            Some(vec!["0.2.42".to_string(), "0.2.41".to_string()])
        );
        assert_eq!(parse_brew_versions("rumdl-extra 1.0\n", "rumdl"), None);
        assert_eq!(parse_brew_versions("", "rumdl"), None);
    }

    #[test]
    fn cellar_version_comes_from_the_keg_path() {
        let keg = Path::new("/opt/homebrew/Cellar/rumdl/0.2.42");
        assert_eq!(parse_cellar_version(keg, "rumdl"), Some("0.2.42".into()));
        assert_eq!(parse_cellar_version(keg, "other"), None);
    }

    #[test]
    fn a_keg_path_names_its_version_wherever_the_prefix_sits() {
        for prefix in ["/opt/homebrew", "/usr/local", "/home/linuxbrew/.linuxbrew"] {
            let file = PathBuf::from(prefix).join("Cellar/rumdl/0.2.42/bin/rumdl");
            assert_eq!(
                brew_keg_version(&file),
                Some("0.2.42".into()),
                "{}",
                file.display()
            );
        }
        // A formula whose executable name differs is still the keg's.
        assert_eq!(
            brew_keg_version(Path::new("/opt/homebrew/Cellar/todoist-cli/1.62.1/bin/td")),
            Some("1.62.1".into())
        );
        // A date-style version, which Homebrew also uses.
        assert_eq!(
            brew_keg_version(Path::new("/opt/homebrew/Cellar/x/2026-07-31/bin/x")),
            Some("2026-07-31".into())
        );
    }

    #[test]
    fn a_path_outside_a_keg_names_no_version() {
        for path in [
            "/home/u/.cargo/bin/rumdl",
            // A directory named Cellar that is not Homebrew's: the component
            // where a version belongs is not one.
            "/home/u/Cellar/bin/rumdl",
            // Truncated below the version component.
            "/opt/homebrew/Cellar/rumdl",
        ] {
            assert_eq!(brew_keg_version(Path::new(path)), None, "{path}");
        }
    }

    fn install_of(manager: Manager, source: Source) -> Install {
        Install {
            manager,
            package: "rumdl".to_string(),
            version: "0.2.42".to_string(),
            source,
            bins: vec!["rumdl".to_string()],
            bin_paths: Vec::new(),
            root: None,
        }
    }

    #[test]
    fn install_commands_pin_the_version_per_manager() {
        assert_eq!(
            install_commands(&install_of(Manager::Cargo, Source::Registry), "0.2.48"),
            vec![vec!["cargo", "install", "rumdl@0.2.48", "--force"]]
        );
        assert_eq!(
            install_commands(&install_of(Manager::Uv, Source::Registry), "0.2.48"),
            vec![vec![
                "uv",
                "tool",
                "install",
                "rumdl==0.2.48",
                "--reinstall",
                "--refresh"
            ]]
        );
        assert_eq!(
            install_commands(&install_of(Manager::Npm, Source::Registry), "0.2.48"),
            vec![vec!["npm", "install", "-g", "rumdl@0.2.48"]]
        );
        assert_eq!(
            install_commands(&install_of(Manager::Brew, Source::Registry), "0.2.48"),
            vec![vec!["brew", "update"], vec!["brew", "upgrade", "rumdl"]]
        );
    }

    #[test]
    fn only_a_manager_with_a_cache_to_bypass_is_retried() {
        assert_eq!(
            retry_commands(&install_of(Manager::Uv, Source::Registry), "0.2.48").unwrap(),
            vec![vec![
                "uv",
                "tool",
                "install",
                "rumdl==0.2.48",
                "--reinstall",
                "--refresh",
                "--no-cache"
            ]]
        );
        assert_eq!(
            retry_commands(&install_of(Manager::Npm, Source::Registry), "0.2.48").unwrap(),
            vec![vec![
                "npm",
                "install",
                "-g",
                "rumdl@0.2.48",
                "--prefer-online"
            ]]
        );
        // cargo refreshes its index on every install and brew's own first
        // command is `brew update`, so a second attempt would repeat the first.
        // A cargo retry would also mean a second full build.
        assert!(retry_commands(&install_of(Manager::Cargo, Source::Registry), "0.2.48").is_none());
        assert!(
            retry_commands(
                &install_of(Manager::Cargo, Source::Path(PathBuf::from("/src/rumdl"))),
                "0.2.48"
            )
            .is_none()
        );
        assert!(retry_commands(&install_of(Manager::Brew, Source::Registry), "0.2.48").is_none());
    }

    #[test]
    fn a_retry_is_the_planned_install_and_not_a_second_spelling_of_it() {
        let install = install_of(Manager::Uv, Source::Registry);
        let planned = install_commands(&install, "0.2.48");
        let retry = retry_commands(&install, "0.2.48").expect("uv has a cache to bypass");
        assert_eq!(retry.len(), planned.len());
        for (retry, planned) in retry.iter().zip(&planned) {
            assert_eq!(
                &retry[..planned.len()],
                &planned[..],
                "the retry must install exactly what the plan did"
            );
            assert_eq!(retry.len(), planned.len() + 1, "adding only the bypass");
        }
    }

    #[test]
    fn a_path_install_is_refreshed_from_its_own_directory() {
        let install = install_of(Manager::Cargo, Source::Path(PathBuf::from("/src/rumdl")));
        assert_eq!(
            install_commands(&install, "0.2.48"),
            vec![vec!["cargo", "install", "--path", "/src/rumdl", "--force"]]
        );
    }
}
