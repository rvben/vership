pub mod checkers;
#[cfg(test)]
pub(crate) mod fixture;
mod homebrew;
pub mod report;
pub mod targets;

#[cfg(test)]
mod concurrency_tests;

use std::path::PathBuf;

use semver::Version;

use crate::context::ReleaseContext;
use crate::error::{Error, Result};
use crate::output::OutputConfig;

/// Run post-release verification for `version` (defaults to the on-disk version).
pub fn run(
    version: Option<&str>,
    only: Option<&str>,
    skip: Option<&str>,
    output: &OutputConfig,
) -> Result<()> {
    run_in(&ReleaseContext::resolve(None)?, version, only, skip, output)
}

/// What one verification run checks, resolved without touching the network.
#[derive(Debug)]
pub(crate) struct Plan {
    pub version: String,
    pub tag: String,
    pub targets: Vec<targets::Target>,
}

/// Resolve the version, tag and targets `run_in` checks for the selected
/// project. Manifests are read from `ctx.root`, the remote from `ctx.repo`.
pub(crate) fn plan(
    ctx: &ReleaseContext,
    version: Option<&str>,
    only: Option<&str>,
    skip: Option<&str>,
) -> Result<Plan> {
    let parsed = resolve_version_in(ctx, version)?;
    let version = parsed.to_string();
    let remote = crate::git::remote_url(&ctx.repo)?;
    let wanted = targets::wanted_targets(&ctx.config.verify, only, skip)?;
    let resolved = project_targets(ctx, remote.as_deref(), Some(&version), &|name: &str| {
        wanted.contains(&name)
    })?;
    // A request the project cannot answer is a mistake to report, whether its
    // targets are declared or detected: dropping it would read as a pass.
    let targets = match &ctx.verify_targets {
        Some(declared) => {
            let available: Vec<&str> = declared
                .iter()
                .map(String::as_str)
                .filter(|name| !ctx.config.verify.skip.iter().any(|s| s == name))
                .collect();
            targets::narrow_targets(resolved, &available, only, skip)?
        }
        None => targets::select_detected(resolved, &ctx.config.verify.skip, only, skip)?,
    };
    if targets.is_empty() {
        return Err(Error::Config(
            "no verify targets detected or selected".to_string(),
        ));
    }
    Ok(Plan {
        tag: ctx.tag(&parsed),
        version,
        targets,
    })
}

/// The targets the selected project publishes to.
///
/// A declared `verify.targets` list is taken literally; a named project must
/// declare one, so nothing about it is inferred from the repository. Without
/// one, targets are detected from the project root as they always were, minus
/// anything inside a registered independent project.
///
/// Only targets `wanted` accepts are resolved, so only their manifests are
/// read; see [`targets::Scope`].
pub(crate) fn project_targets(
    ctx: &ReleaseContext,
    remote: Option<&str>,
    version: Option<&str>,
    wanted: &dyn Fn(&str) -> bool,
) -> Result<Vec<targets::Target>> {
    let config = &ctx.config.verify;
    if let Some(declared) = &ctx.verify_targets {
        return targets::declared_targets(
            &ctx.root,
            config,
            remote,
            declared,
            ctx.name.is_some(),
            wanted,
        );
    }
    if ctx.name.is_some() {
        return Err(Error::Config(
            "named projects must explicitly declare nonempty verify.targets".to_string(),
        ));
    }
    let excluded = independent_below(ctx);
    targets::detect_targets_in(
        &ctx.root,
        config,
        remote,
        publishes_only_git_tag(ctx),
        &targets::Scope {
            version,
            excluded: &excluded,
            wanted,
        },
    )
}

/// Whether the selected project's only published artifact is its git tag (e.g.
/// an Ansible collection), so nothing else is detected for it. Best-effort: a
/// project type that cannot be detected reads as publishing more than the tag.
pub(crate) fn publishes_only_git_tag(ctx: &ReleaseContext) -> bool {
    crate::project::detect(&ctx.root, ctx.config.project.project_type.as_deref())
        .map(|p| p.publishes_only_git_tag())
        .unwrap_or(false)
}

/// The roots of registered independent projects below the selected root. Their
/// packages are released on their own tags, so the selected project neither
/// verifies nor installs them, whatever version they carry.
pub(crate) fn independent_below(ctx: &ReleaseContext) -> Vec<PathBuf> {
    ctx.independent_roots
        .iter()
        .filter(|root| **root != ctx.root && root.starts_with(&ctx.root))
        .cloned()
        .collect()
}

/// Run post-release verification for the selected project.
pub(crate) fn run_in(
    ctx: &ReleaseContext,
    version: Option<&str>,
    only: Option<&str>,
    skip: Option<&str>,
    output: &OutputConfig,
) -> Result<()> {
    let Plan {
        version,
        tag,
        targets,
    } = plan(ctx, version, only, skip)?;
    let repo = ctx.repo.as_path();

    let agent = checkers::default_agent();
    let reports = check_targets(&targets, |target| match target {
        targets::Target::Tag => match crate::git::remote_tag_exists(repo, &tag) {
            Ok(true) => CheckResult::Found(tag.clone()),
            Ok(false) => CheckResult::NotFound,
            Err(e) => CheckResult::Error(e.to_string()),
        },
        targets::Target::Release => checkers::release(repo, &tag, &version),
        targets::Target::Crates { name } => {
            checkers::crates(&agent, checkers::CRATES_IO, name, &version)
        }
        targets::Target::Pypi { name } => checkers::pypi(&agent, checkers::PYPI, name, &version),
        targets::Target::Npm { name } => checkers::npm(&agent, checkers::NPM, name, &version),
        targets::Target::Homebrew { tap, formulas } => {
            checkers::homebrew(&agent, checkers::RAW_GITHUB, tap, formulas, &version)
        }
        targets::Target::Ghcr { image } => {
            let cred = checkers::resolve_ghcr_credential();
            checkers::ghcr(&agent, checkers::GHCR, image, &version, cred.as_ref())
        }
    });

    report::render(&version, &reports, output);
    outcome(&version, &reports)
}

/// The command's result for a set of reports. A target that refused access
/// cannot pass however long the caller waits, so it is a plain error rather
/// than the retryable `unpublished` outcome, even when other targets are
/// still missing the version.
fn outcome(version: &str, reports: &[TargetReport]) -> Result<()> {
    let denied: Vec<String> = reports
        .iter()
        .filter(|r| !r.ok && !r.retryable)
        .map(|r| match &r.detail {
            Some(detail) => format!("{} ({detail})", r.name),
            None => r.name.clone(),
        })
        .collect();
    if !denied.is_empty() {
        return Err(Error::Other(format!(
            "{version} cannot be verified on: {}",
            denied.join(", ")
        )));
    }
    let failed: Vec<&str> = reports
        .iter()
        .filter(|r| !r.ok)
        .map(|r| r.name.as_str())
        .collect();
    if failed.is_empty() {
        Ok(())
    } else {
        Err(Error::Unpublished(format!(
            "{version} missing on: {}",
            failed.join(", ")
        )))
    }
}

// Target checks are independent read-only operations. Bound threads even when
// a release has many packages, and restore plan order before rendering results.
const MAX_VERIFY_WORKERS: usize = 4;

fn check_targets(
    targets: &[targets::Target],
    check: impl Fn(&targets::Target) -> CheckResult + Sync,
) -> Vec<TargetReport> {
    if targets.len() <= 1 {
        return targets
            .iter()
            .map(|t| TargetReport::from_result(t.name(), check(t)))
            .collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut reports = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..targets.len().min(MAX_VERIFY_WORKERS))
            .map(|_| {
                let next = &next;
                let check = &check;
                scope.spawn(move || {
                    let mut reports = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(target) = targets.get(i) else { break };
                        reports.push((i, TargetReport::from_result(target.name(), check(target))));
                    }
                    reports
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().expect("verification worker panicked"))
            .collect::<Vec<_>>()
    });
    reports.sort_unstable_by_key(|(i, _)| *i);
    reports.into_iter().map(|(_, report)| report).collect()
}

/// The version to verify for the selected project.
///
/// An explicit version is a full semantic version, written bare, with the
/// project's tag prefix, or with the legacy `v`. Otherwise the project's own
/// version (its manifest, or its tag namespace for a tag-versioned type),
/// falling back to the latest tag in the project's namespace.
pub(crate) fn resolve_version_in(ctx: &ReleaseContext, explicit: Option<&str>) -> Result<Version> {
    if let Some(text) = explicit {
        // Bare first: a prefix may be empty, or start with characters that a
        // version can also start with, and must not eat part of a bare version.
        let spellings = [
            Some(text),
            text.strip_prefix(ctx.prefix.as_str()),
            text.strip_prefix('v'),
        ];
        return match spellings
            .into_iter()
            .flatten()
            .find_map(|spelling| Version::parse(spelling).ok())
        {
            Some(version) => Ok(version),
            None => Err(Error::Version(format!(
                "invalid version '{text}': expected a semantic version, bare or as a release tag"
            ))),
        };
    }
    let project_type = ctx.config.project.project_type.as_deref();
    if let Ok(project) = crate::project::detect(&ctx.root, project_type)
        && let Ok(version) = ctx.version(project.as_ref())
    {
        return Ok(version);
    }
    if let Some(version) = ctx
        .latest_tag(None, false)?
        .and_then(|tag| ctx.tag_version(&tag))
    {
        return Ok(version);
    }
    Err(Error::Version(
        "could not determine version to verify: pass it explicitly".to_string(),
    ))
}

/// Result of checking one target for a specific version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckResult {
    /// The exact expected version is live.
    Found(String),
    /// The target exists but serves a different version.
    FoundOld(String),
    /// The target has no trace of the package or version.
    NotFound,
    /// The check itself could not complete (network, server error). Retryable.
    Error(String),
    /// The registry refused access (HTTP 401/403), so the version cannot be
    /// seen until the credential changes. Retrying does not help.
    Denied(String),
}

/// One row of the verification report.
#[derive(Debug)]
pub struct TargetReport {
    pub name: String,
    pub ok: bool,
    pub found: Option<String>,
    pub detail: Option<String>,
    /// False when waiting cannot make this target pass (access was refused).
    pub retryable: bool,
}

impl TargetReport {
    pub fn from_result(name: &str, result: CheckResult) -> Self {
        match result {
            CheckResult::Found(v) => TargetReport {
                name: name.to_string(),
                ok: true,
                found: Some(v),
                detail: None,
                retryable: false,
            },
            CheckResult::FoundOld(v) => TargetReport {
                name: name.to_string(),
                ok: false,
                found: Some(v.clone()),
                detail: Some(format!("found {v} instead")),
                retryable: true,
            },
            CheckResult::NotFound => TargetReport {
                name: name.to_string(),
                ok: false,
                found: None,
                detail: Some("not found".to_string()),
                retryable: true,
            },
            CheckResult::Error(e) => TargetReport {
                name: name.to_string(),
                ok: false,
                found: None,
                detail: Some(format!("check error: {e}")),
                retryable: true,
            },
            CheckResult::Denied(e) => TargetReport {
                name: name.to_string(),
                ok: false,
                found: None,
                detail: Some(format!("access denied: {e}")),
                retryable: false,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::{context, monorepo, write};
    use super::targets::Target;
    use super::*;

    fn pypi_names(targets: &[Target]) -> Vec<&str> {
        targets
            .iter()
            .filter_map(|t| match t {
                Target::Pypi { name } => Some(name.as_str()),
                _ => None,
            })
            .collect()
    }

    fn error<T: std::fmt::Debug>(result: Result<T>) -> String {
        result.unwrap_err().to_string()
    }

    fn reports(results: Vec<(&str, CheckResult)>) -> Vec<TargetReport> {
        results
            .into_iter()
            .map(|(name, result)| TargetReport::from_result(name, result))
            .collect()
    }

    #[test]
    fn a_refused_target_is_not_retryable_even_beside_a_missing_one() {
        let err = outcome(
            "1.2.3",
            &reports(vec![
                ("crates", CheckResult::NotFound),
                ("ghcr", CheckResult::Denied("HTTP 401".to_string())),
            ]),
        )
        .unwrap_err();
        assert_eq!(err.exit_code(), crate::error::exit_codes::GENERAL_ERROR);
        let message = err.to_string();
        assert!(
            message.contains("cannot be verified on: ghcr (access denied: HTTP 401)"),
            "{message}"
        );
    }

    #[test]
    fn missing_and_transiently_failing_targets_stay_retryable() {
        let err = outcome(
            "1.2.3",
            &reports(vec![
                ("crates", CheckResult::NotFound),
                ("pypi", CheckResult::Error("HTTP 503".to_string())),
                ("tag", CheckResult::Found("v1.2.3".to_string())),
            ]),
        )
        .unwrap_err();
        assert_eq!(err.exit_code(), crate::error::exit_codes::UNPUBLISHED);
        assert_eq!(
            err.to_string(),
            "Unpublished: 1.2.3 missing on: crates, pypi"
        );
        assert!(
            outcome(
                "1.2.3",
                &reports(vec![("tag", CheckResult::Found("v1.2.3".to_string()))])
            )
            .is_ok()
        );
    }

    #[test]
    fn the_root_does_not_verify_a_registered_project_at_its_own_version() {
        // mono-py is pinned to 1.0.0, exactly the root release, and sits where
        // the packaging scan looks. Version equality is what claims a pinned
        // companion, so only registration can keep it out.
        let repo = monorepo();
        let plan = plan(&context(repo.path(), None), Some("1.0.0"), None, None).unwrap();
        assert_eq!(pypi_names(&plan.targets), vec!["mono", "mono-sdk"]);
        assert_eq!(plan.tag, "v1.0.0");

        // The negative control: the same tree scanned without the registry
        // claims mono-py, so the exclusion above is what removed it.
        let unregistered = targets::detect_targets(
            &context(repo.path(), None).root,
            &Default::default(),
            Some("https://github.com/acme/mono"),
            false,
            Some("1.0.0"),
        )
        .unwrap();
        assert_eq!(
            pypi_names(&unregistered),
            vec!["mono", "mono-py", "mono-sdk"]
        );
    }

    #[test]
    fn a_named_project_verifies_exactly_its_declared_targets() {
        // The root workflow publishes to PyPI, ghcr and Homebrew; none of that
        // is the cli project's, and none of it may be inferred for it.
        let repo = monorepo();
        let plan = plan(&context(repo.path(), Some("cli")), None, None, None).unwrap();
        assert_eq!(
            plan.targets,
            vec![
                Target::Tag,
                Target::Crates {
                    name: "mono-cli".to_string()
                }
            ]
        );
        assert_eq!(plan.version, "0.3.0", "the project's own manifest version");
        assert_eq!(plan.tag, "cli-v0.3.0");

        let py = plan_for(&repo, "py", None);
        assert_eq!(
            py.targets,
            vec![Target::Pypi {
                name: "mono-py".to_string()
            }]
        );
        assert_eq!(py.tag, "py-v1.0.0");
    }

    fn plan_for(repo: &tempfile::TempDir, project: &str, version: Option<&str>) -> Plan {
        plan(&context(repo.path(), Some(project)), version, None, None).unwrap()
    }

    #[test]
    fn an_explicit_version_is_a_full_semver_in_the_projects_namespace() {
        let repo = monorepo();
        for written in ["0.4.0", "cli-v0.4.0", "v0.4.0"] {
            let plan = plan_for(&repo, "cli", Some(written));
            assert_eq!(
                (plan.version.as_str(), plan.tag.as_str()),
                ("0.4.0", "cli-v0.4.0"),
                "{written}"
            );
        }
        let ctx = context(repo.path(), Some("cli"));
        for rejected in ["0.4", "py-v0.4.0", "cli-0.4.0"] {
            let err = error(plan(&ctx, Some(rejected), None, None));
            assert!(err.contains(rejected), "{rejected}: {err}");
        }
    }

    #[test]
    fn a_manifest_only_an_unwanted_target_reads_cannot_fail_the_run() {
        // A Rust tool with a stray, malformed package.json. Only the npm
        // target reads it, so a run that narrows to other targets or skips
        // npm never asks a question that file answers.
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        super::fixture::git(root, &["init", "-q"]);
        super::fixture::git(
            root,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/acme/tool.git",
            ],
        );
        write(
            root,
            "Cargo.toml",
            "[package]\nname = \"tool\"\nversion = \"1.0.0\"\n",
        );
        write(root, "src/main.rs", "fn main() {}\n");
        write(root, "package.json", "{ broken\n");

        let ctx = context(root, None);
        for (only, skip) in [(Some("tag,crates"), None), (None, Some("npm"))] {
            let plan = plan(&ctx, Some("1.0.0"), only, skip)
                .unwrap_or_else(|e| panic!("--targets {only:?} --skip {skip:?}: {e}"));
            assert!(!plan.targets.iter().any(|t| t.name() == "npm"));
        }
        write(root, "vership.toml", "[verify]\nskip = [\"npm\"]\n");
        plan(&context(root, None), Some("1.0.0"), None, None).expect("verify.skip");

        // A declared list narrowed away from npm does not read it either, and
        // an undeclared request still names the whole declared contract.
        write(
            root,
            "vership.toml",
            "[verify]\ntargets = [\"tag\", \"npm\"]\n",
        );
        let declared = context(root, None);
        let plan_tag = plan(&declared, Some("1.0.0"), Some("tag"), None).unwrap();
        assert_eq!(plan_tag.targets, vec![Target::Tag]);
        let err = error(plan(&declared, Some("1.0.0"), Some("crates"), None));
        assert!(err.contains("(tag, npm)"), "{err}");

        // The control: a run that wants npm reads the file, fails on it, and
        // names it by path.
        std::fs::remove_file(root.join("vership.toml")).unwrap();
        let err = error(plan(&context(root, None), Some("1.0.0"), None, None));
        assert!(err.contains("/package.json: key must be a string"), "{err}");
    }

    #[test]
    fn a_configured_skip_keeps_detection_away_from_the_skipped_manifest() {
        // The library entry point honours verify.skip before reading, as the
        // CLI does: a skipped npm target never parses package.json.
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        write(root, "package.json", "{ broken\n");
        write(root, "vership.toml", "[verify]\nskip = [\"npm\"]\n");
        let skipping = context(root, None);
        targets::detect_targets(root, &skipping.config.verify, None, false, None)
            .expect("verify.skip");
        // The control: without the skip the same call reads and fails.
        std::fs::remove_file(root.join("vership.toml")).unwrap();
        let err = error(targets::detect_targets(
            root,
            &context(root, None).config.verify,
            None,
            false,
            None,
        ));
        assert!(err.contains("/package.json: key must be a string"), "{err}");
    }

    #[test]
    fn a_skipped_crate_is_not_read_when_no_formula_takes_its_name() {
        // Cargo.toml names the crates target and the default Homebrew
        // formula. With crates skipped and no tap in sight, nothing asks.
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let origin = Some("https://github.com/acme/tool.git");
        write(root, "Cargo.toml", "[package\n");
        write(root, "vership.toml", "[verify]\nskip = [\"crates\"]\n");
        let found = targets::detect_targets(
            root,
            &context(root, None).config.verify,
            origin,
            false,
            None,
        )
        .expect("no target needs Cargo.toml");
        assert_eq!(found, vec![Target::Tag, Target::Release]);
        // The control: a tap makes Homebrew a target whose formula defaults
        // to the crate name, so the manifest is read and its error surfaces.
        write(
            root,
            "vership.toml",
            "[verify]\nskip = [\"crates\"]\ntap = \"acme/homebrew-tap\"\n",
        );
        let err = error(targets::detect_targets(
            root,
            &context(root, None).config.verify,
            origin,
            false,
            None,
        ));
        assert!(err.contains("Cargo.toml"), "{err}");
    }

    #[test]
    fn an_explicit_formula_needs_no_cargo_manifest() {
        // verify.formula names the formula, so a Homebrew-only run has no
        // question for Cargo.toml and a malformed one cannot fail it.
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        super::fixture::git(root, &["init", "-q"]);
        super::fixture::git(
            root,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/acme/tool.git",
            ],
        );
        write(root, "Cargo.toml", "[package\n");
        write(
            root,
            "vership.toml",
            "[verify]\ntap = \"acme/homebrew-tap\"\nformula = \"tool\"\n",
        );
        let plan = plan(&context(root, None), Some("1.0.0"), Some("homebrew"), None)
            .expect("explicit formula");
        assert_eq!(
            plan.targets,
            vec![Target::Homebrew {
                tap: "acme/homebrew-tap".to_string(),
                formulas: vec!["tool".to_string()],
            }]
        );
        // The control: the default formula is the crate name, so Cargo.toml
        // is read and its parse error surfaces.
        write(
            root,
            "vership.toml",
            "[verify]\ntap = \"acme/homebrew-tap\"\n",
        );
        let err = error(plan_of(root, Some("homebrew")));
        assert!(err.contains("Cargo.toml"), "{err}");
    }

    fn plan_of(root: &std::path::Path, only: Option<&str>) -> Result<Plan> {
        plan(&context(root, None), Some("1.0.0"), only, None)
    }

    #[test]
    fn a_detected_project_tolerates_an_unknown_configured_skip() {
        // verify.skip is validated against a declared list only; a project
        // whose targets are detected keeps the lenient reading it always had.
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        super::fixture::git(root, &["init", "-q"]);
        super::fixture::git(
            root,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/acme/tool.git",
            ],
        );
        write(root, "vership.toml", "[verify]\nskip = [\"tags\"]\n");
        let plan = plan_of(root, Some("tag")).expect("lenient verify.skip");
        assert_eq!(plan.targets, vec![Target::Tag]);
    }

    #[test]
    fn targets_can_only_narrow_a_declared_list() {
        let repo = monorepo();
        let ctx = context(repo.path(), Some("cli"));
        let narrowed = plan(&ctx, None, Some("crates"), None).unwrap();
        assert_eq!(narrowed.targets.len(), 1);
        assert_eq!(narrowed.targets[0].name(), "crates");

        // pypi is a real target name, just not this project's: asking for it
        // must not read as a pass over nothing.
        let err = error(plan(&ctx, None, Some("crates,pypi"), None));
        assert!(
            err.contains("'pypi'") && err.contains("tag, crates"),
            "{err}"
        );
        let err = error(plan(&ctx, None, None, Some("crate")));
        assert!(err.contains("unknown target 'crate'"), "{err}");

        // The root detects its targets and holds a request to them too.
        let root = context(repo.path(), None);
        let err = error(plan(&root, Some("1.0.0"), Some("npm"), None));
        assert!(err.contains("'npm' was not detected"), "{err}");
    }

    #[test]
    fn a_requested_target_that_is_not_detected_fails_instead_of_being_dropped() {
        // A Blood package is released by its git tag alone, so a run asked for
        // the tag and the GitHub release must not pass on the tag.
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        super::fixture::git(root, &["init", "-q"]);
        super::fixture::git(
            root,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/acme/tool.blood.git",
            ],
        );
        write(
            root,
            "package.blood",
            "Package { name: \"tool\", version: \"1.0.0\" }\n",
        );
        for only in ["tag,release", "release,tag", "release"] {
            let err = error(plan_of(root, Some(only)));
            assert!(
                err.contains("'release' was not detected") && err.contains("verify.targets"),
                "{only}: {err}"
            );
        }

        // The controls: what is detected can be asked for, a target dropped by
        // --skip is not a request, and declaring the target allows it.
        for (only, skip) in [
            (None, None),
            (Some("tag"), None),
            (Some("tag,release"), Some("release")),
        ] {
            let plan = plan(&context(root, None), Some("1.0.0"), only, skip)
                .unwrap_or_else(|e| panic!("--targets {only:?} --skip {skip:?}: {e}"));
            assert_eq!(plan.targets, vec![Target::Tag]);
        }
        write(
            root,
            "vership.toml",
            "[verify]\ntargets = [\"tag\", \"release\"]\n",
        );
        let declared = plan_of(root, Some("tag,release")).expect("declared targets");
        assert_eq!(declared.targets, vec![Target::Tag, Target::Release]);
    }

    #[test]
    fn a_requested_target_that_the_config_skips_names_the_setting() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        super::fixture::git(root, &["init", "-q"]);
        super::fixture::git(
            root,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/acme/tool.git",
            ],
        );
        write(root, "vership.toml", "[verify]\nskip = [\"release\"]\n");
        let err = error(plan_of(root, Some("tag,release")));
        assert!(err.contains("'release' is skipped by verify.skip"), "{err}");
        let plan = plan_of(root, Some("tag")).expect("a target that is not skipped");
        assert_eq!(plan.targets, vec![Target::Tag]);
    }

    #[test]
    fn a_named_project_must_configure_identities_the_monorepo_cannot_supply() {
        // The repository is named mono; a formula or image defaulted from that
        // names some other artifact than this project's.
        let repo = monorepo();
        let cli = repo.path().join("packages/cli");
        let declare = |verify: &str| {
            write(&cli, "vership.toml", verify);
            plan(&context(repo.path(), Some("cli")), None, None, None)
        };
        let homebrew = "[verify]\ntargets = [\"homebrew\"]\n";
        assert!(error(declare(homebrew)).contains("verify.tap"));
        let tap_only = "[verify]\ntargets = [\"homebrew\"]\ntap = \"acme/homebrew-tap\"\n";
        assert!(error(declare(tap_only)).contains("verify.formula"));
        assert!(error(declare("[verify]\ntargets = [\"ghcr\"]\n")).contains("verify.image"));

        let configured = "[verify]\ntargets = [\"homebrew\", \"ghcr\"]\n\
                          tap = \"acme/homebrew-tap\"\nformula = \"mono-cli\"\nimage = \"acme/cli\"\n";
        assert_eq!(
            declare(configured).unwrap().targets,
            vec![
                Target::Homebrew {
                    tap: "acme/homebrew-tap".to_string(),
                    formulas: vec!["mono-cli".to_string()]
                },
                Target::Ghcr {
                    image: "acme/cli".to_string()
                }
            ]
        );
    }

    #[test]
    fn a_declared_list_must_be_valid_and_resolvable() {
        let repo = monorepo();
        let cli = repo.path().join("packages/cli");
        let declare = |verify: &str| {
            write(&cli, "vership.toml", verify);
            error(
                ReleaseContext::at(repo.path(), Some("cli"))
                    .and_then(|ctx| plan(&ctx, None, None, None)),
            )
        };
        let duplicate = declare("[verify]\ntargets = [\"tag\", \"tag\"]\n");
        assert!(duplicate.contains("duplicate target 'tag'"), "{duplicate}");
        let unknown = declare("[verify]\ntargets = [\"pip\"]\n");
        assert!(unknown.contains("unknown target 'pip'"), "{unknown}");
        let bad_skip = declare("[verify]\ntargets = [\"tag\"]\nskip = [\"tags\"]\n");
        assert!(bad_skip.contains("verify.skip"), "{bad_skip}");
        // A declared registry the manifest cannot back is a mistake, not an
        // empty check.
        let no_npm = declare("[verify]\ntargets = [\"tag\", \"npm\"]\n");
        assert!(no_npm.contains("'npm'"), "{no_npm}");
        write(
            &cli,
            "Cargo.toml",
            "[package]\nname = \"mono-cli\"\nversion = \"0.3.0\"\npublish = false\n\n[workspace]\n",
        );
        let unpublished = declare("[verify]\ntargets = [\"crates\"]\n");
        assert!(
            unpublished.contains("not published to crates.io"),
            "{unpublished}"
        );
    }
}
