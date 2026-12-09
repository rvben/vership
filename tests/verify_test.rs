use std::fs;
use std::path::Path;

use vership::config::VerifyConfig;
use vership::verify::targets::{Target, detect_targets};

fn write(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn names(targets: &[Target]) -> Vec<&'static str> {
    targets.iter().map(|t| t.name()).collect()
}

#[test]
fn rust_repo_detects_tag_release_crates() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "Cargo.toml",
        "[package]\nname = \"mycrate\"\nversion = \"1.0.0\"\n",
    );
    let targets = detect_targets(
        dir.path(),
        &VerifyConfig::default(),
        Some("https://github.com/rvben/mycrate"),
        false,
        None,
    )
    .unwrap();
    assert_eq!(names(&targets), vec!["tag", "release", "crates"]);
    assert!(
        targets
            .iter()
            .any(|t| matches!(t, Target::Crates { name } if name == "mycrate"))
    );
}

#[test]
fn publish_false_skips_crates() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "Cargo.toml",
        "[package]\nname = \"internal\"\nversion = \"1.0.0\"\npublish = false\n",
    );
    let targets = detect_targets(
        dir.path(),
        &VerifyConfig::default(),
        Some("https://github.com/rvben/internal"),
        false,
        None,
    )
    .unwrap();
    assert!(!names(&targets).contains(&"crates"));
}

#[test]
fn pyproject_detects_pypi() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "pyproject.toml",
        "[project]\nname = \"mypkg\"\nversion = \"1.0.0\"\n",
    );
    let targets = detect_targets(dir.path(), &VerifyConfig::default(), None, false, None).unwrap();
    assert!(
        targets
            .iter()
            .any(|t| matches!(t, Target::Pypi { name } if name == "mypkg"))
    );
}

/// A publish workflow plus a `pyproject.toml` under `packaging/`, which is the
/// shape of a repo whose primary artifact is not Python: the wheel wraps a
/// binary and is built from a subdirectory, so the root carries no
/// `pyproject.toml` at all. Reading only the root reports the release as fully
/// published while the registry it actually ships to went unchecked.
fn wheel_from_subdirectory(dir: &Path) {
    write(
        dir,
        ".github/workflows/release.yml",
        "jobs:\n  publish:\n    steps:\n      - uses: pypa/gh-action-pypi-publish@release/v1\n",
    );
    write(
        dir,
        "packaging/python/pyproject.toml",
        "[project]\nname = \"mytool\"\ndynamic = [\"version\"]\n",
    );
}

#[test]
fn a_wheel_built_from_a_subdirectory_is_detected() {
    let dir = tempfile::tempdir().unwrap();
    wheel_from_subdirectory(dir.path());
    let targets = detect_targets(
        dir.path(),
        &VerifyConfig::default(),
        Some("https://github.com/rvben/mytool"),
        false,
        Some("1.2.3"),
    )
    .unwrap();
    assert!(
        targets
            .iter()
            .any(|t| matches!(t, Target::Pypi { name } if name == "mytool")),
        "got {targets:?}"
    );
}

#[test]
fn a_subdirectory_wheel_needs_a_publish_workflow() {
    // The negative control for the test above, against the same tree: without
    // evidence the repo publishes to PyPI, a stray packaging manifest is not a
    // release target. This is the gate ghcr and homebrew already apply.
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "packaging/python/pyproject.toml",
        "[project]\nname = \"mytool\"\ndynamic = [\"version\"]\n",
    );
    let targets = detect_targets(
        dir.path(),
        &VerifyConfig::default(),
        Some("https://github.com/rvben/mytool"),
        false,
        Some("1.2.3"),
    )
    .unwrap();
    assert!(!names(&targets).contains(&"pypi"), "got {targets:?}");
}

#[test]
fn an_independently_versioned_companion_is_not_part_of_this_release() {
    // shinyhub-identity's shape: a helper SDK published by the same workflow on
    // its own version line, with `skip-existing: true` so a tag that does not
    // bump it republishes nothing. Verifying it at the release version reports
    // a missing package for a release that is entirely correct.
    let dir = tempfile::tempdir().unwrap();
    wheel_from_subdirectory(dir.path());
    write(
        dir.path(),
        "packaging/python-identity/pyproject.toml",
        "[project]\nname = \"mytool-identity\"\nversion = \"0.2.0\"\n[build-system]\nrequires = [\"hatchling\"]\nbuild-backend = \"hatchling.build\"\n",
    );
    let targets = detect_targets(
        dir.path(),
        &VerifyConfig::default(),
        Some("https://github.com/rvben/mytool"),
        false,
        Some("1.2.3"),
    )
    .unwrap();
    let pypi: Vec<&String> = targets
        .iter()
        .filter_map(|t| match t {
            Target::Pypi { name } => Some(name),
            _ => None,
        })
        .collect();
    assert_eq!(pypi, vec!["mytool"], "got {targets:?}");
}

#[test]
fn a_companion_pinned_to_the_release_version_is_verified() {
    // The positive control for the exclusion above: the rule is "carries a
    // version of its own", not "lives in a subdirectory". A package pinned to
    // the version being released ships with it and must be checked.
    let dir = tempfile::tempdir().unwrap();
    wheel_from_subdirectory(dir.path());
    write(
        dir.path(),
        "packaging/python-plugin/pyproject.toml",
        "[project]\nname = \"mytool-plugin\"\nversion = \"1.2.3\"\n[build-system]\nrequires = [\"hatchling\"]\nbuild-backend = \"hatchling.build\"\n",
    );
    let targets = detect_targets(
        dir.path(),
        &VerifyConfig::default(),
        Some("https://github.com/rvben/mytool"),
        false,
        Some("1.2.3"),
    )
    .unwrap();
    assert!(
        targets
            .iter()
            .any(|t| matches!(t, Target::Pypi { name } if name == "mytool-plugin")),
        "got {targets:?}"
    );
}

#[test]
fn a_sample_app_pinned_at_the_release_version_is_not_verified() {
    // `uv init` gives every application 0.1.0 and no [build-system]. On a
    // project's own 0.1.0 release that coincidence must not make a sample app
    // a registry the release is checked against: nothing builds it as a
    // package. A setup.py beside a manifest is a build all the same, so the
    // legacy companion at the same version is still claimed.
    let dir = tempfile::tempdir().unwrap();
    wheel_from_subdirectory(dir.path());
    write(
        dir.path(),
        "examples/tour/pyproject.toml",
        "[project]\nname = \"mytool-tour\"\nversion = \"0.1.0\"\n",
    );
    write(
        dir.path(),
        "packaging/python-legacy/pyproject.toml",
        "[project]\nname = \"mytool-legacy\"\nversion = \"0.1.0\"\n",
    );
    write(
        dir.path(),
        "packaging/python-legacy/setup.py",
        "from setuptools import setup\nsetup()\n",
    );
    let targets = detect_targets(
        dir.path(),
        &VerifyConfig::default(),
        Some("https://github.com/rvben/mytool"),
        false,
        Some("0.1.0"),
    )
    .unwrap();
    let pypi: Vec<&str> = targets
        .iter()
        .filter_map(|t| match t {
            Target::Pypi { name } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(pypi, vec!["mytool", "mytool-legacy"], "got {targets:?}");
}

#[test]
fn a_packaging_manifest_in_a_hidden_directory_is_not_a_release_target() {
    // Worktrees live under `.worktrees/` and `.claude/worktrees/`, each holding
    // a full checkout of some other branch. A branch that renames or splits the
    // distribution declares a name this release never publishes, and its
    // version comes from a tag just like the real one, so nothing but the
    // hidden directory itself marks it as not ours.
    let dir = tempfile::tempdir().unwrap();
    wheel_from_subdirectory(dir.path());
    write(
        dir.path(),
        ".worktrees/rename/pyproject.toml",
        "[project]\nname = \"mytool-next\"\ndynamic = [\"version\"]\n",
    );
    let targets = detect_targets(
        dir.path(),
        &VerifyConfig::default(),
        Some("https://github.com/rvben/mytool"),
        false,
        Some("1.2.3"),
    )
    .unwrap();
    let pypi: Vec<&String> = targets
        .iter()
        .filter_map(|t| match t {
            Target::Pypi { name } => Some(name),
            _ => None,
        })
        .collect();
    assert_eq!(pypi, vec!["mytool"], "got {targets:?}");
}

#[test]
fn a_packaging_manifest_below_the_scan_depth_is_not_a_release_target() {
    // The scan is bounded so a deep tree cannot turn every vendored sample into
    // a release target. A worktree's own `packaging/python` sits past that
    // bound, which is the second reason a checkout inside this one is never
    // mistaken for part of this release.
    let dir = tempfile::tempdir().unwrap();
    wheel_from_subdirectory(dir.path());
    write(
        dir.path(),
        "examples/vendored/deep/packaging/pyproject.toml",
        "[project]\nname = \"too-deep\"\ndynamic = [\"version\"]\n",
    );
    let targets = detect_targets(
        dir.path(),
        &VerifyConfig::default(),
        Some("https://github.com/rvben/mytool"),
        false,
        Some("1.2.3"),
    )
    .unwrap();
    let pypi: Vec<&String> = targets
        .iter()
        .filter_map(|t| match t {
            Target::Pypi { name } => Some(name),
            _ => None,
        })
        .collect();
    assert_eq!(pypi, vec!["mytool"], "got {targets:?}");
}

#[test]
fn an_unrelated_nested_project_is_not_a_release_target() {
    // Benchmark harnesses and sample apps carry their own `pyproject.toml` and
    // their own version. Nothing publishes them, and a release that does not
    // contain them is not incomplete.
    let dir = tempfile::tempdir().unwrap();
    wheel_from_subdirectory(dir.path());
    write(
        dir.path(),
        "research/profiling/harness/pyproject.toml",
        "[project]\nname = \"spike-harness\"\nversion = \"0.1.0\"\n",
    );
    let targets = detect_targets(
        dir.path(),
        &VerifyConfig::default(),
        Some("https://github.com/rvben/mytool"),
        false,
        Some("1.2.3"),
    )
    .unwrap();
    assert!(
        !targets
            .iter()
            .any(|t| matches!(t, Target::Pypi { name } if name == "spike-harness")),
        "got {targets:?}"
    );
}

#[test]
fn without_a_release_version_only_tag_derived_distributions_are_claimed() {
    // `update_local` detects targets with no release in hand. A distribution
    // whose version comes from the tag is this project's either way; one
    // pinned to a literal cannot be judged without something to compare it to,
    // and guessing wrong invents a target.
    let dir = tempfile::tempdir().unwrap();
    wheel_from_subdirectory(dir.path());
    write(
        dir.path(),
        "packaging/python-identity/pyproject.toml",
        "[project]\nname = \"mytool-identity\"\nversion = \"0.2.0\"\n[build-system]\nrequires = [\"hatchling\"]\nbuild-backend = \"hatchling.build\"\n",
    );
    let targets = detect_targets(
        dir.path(),
        &VerifyConfig::default(),
        Some("https://github.com/rvben/mytool"),
        false,
        None,
    )
    .unwrap();
    let pypi: Vec<&String> = targets
        .iter()
        .filter_map(|t| match t {
            Target::Pypi { name } => Some(name),
            _ => None,
        })
        .collect();
    assert_eq!(pypi, vec!["mytool"], "got {targets:?}");
}

#[test]
fn private_package_json_skips_npm() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "package.json",
        r#"{"name": "internal-app", "version": "1.0.0", "private": true}"#,
    );
    let targets = detect_targets(dir.path(), &VerifyConfig::default(), None, false, None).unwrap();
    assert!(!names(&targets).contains(&"npm"));
}

#[test]
fn workflow_with_ghcr_detects_ghcr_with_default_image() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        ".github/workflows/release.yml",
        "jobs:\n  docker:\n    steps:\n      - run: docker push ghcr.io/rvben/MyApp:latest\n",
    );
    let targets = detect_targets(
        dir.path(),
        &VerifyConfig::default(),
        Some("https://github.com/rvben/MyApp"),
        false,
        None,
    )
    .unwrap();
    assert!(
        targets
            .iter()
            .any(|t| matches!(t, Target::Ghcr { image } if image == "rvben/myapp"))
    );
}

#[test]
fn workflow_with_homebrew_detects_tap_with_defaults() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        ".github/workflows/release.yml",
        "jobs:\n  brew:\n    steps:\n      - run: ./scripts/bump.sh rvben/homebrew-tap\n",
    );
    let targets = detect_targets(
        dir.path(),
        &VerifyConfig::default(),
        Some("https://github.com/rvben/mytool"),
        false,
        None,
    )
    .unwrap();
    assert!(targets.iter().any(
        |t| matches!(t, Target::Homebrew { tap, formulas } if tap == "rvben/homebrew-tap" && formulas.contains(&"mytool".to_string()))
    ));
}

#[test]
fn config_skip_removes_target() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "Cargo.toml",
        "[package]\nname = \"mycrate\"\nversion = \"1.0.0\"\n",
    );
    let config = VerifyConfig {
        skip: vec!["crates".to_string()],
        ..Default::default()
    };
    let targets = detect_targets(
        dir.path(),
        &config,
        Some("https://github.com/rvben/mycrate"),
        false,
        None,
    )
    .unwrap();
    assert!(!names(&targets).contains(&"crates"));
}

#[test]
fn no_remote_means_no_tag_release_targets() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "Cargo.toml",
        "[package]\nname = \"mycrate\"\nversion = \"1.0.0\"\n",
    );
    let targets = detect_targets(dir.path(), &VerifyConfig::default(), None, false, None).unwrap();
    assert_eq!(names(&targets), vec!["crates"]);
}

#[test]
fn ansible_collection_verifies_tag_only_ignoring_incidental_manifests() {
    // An Ansible collection is consumed by git ref, so the tag is the entire
    // release. With tag_only = true, detection must stop at the tag and ignore
    // the GitHub Release as well as any registry target inferred from incidental
    // package metadata (a tooling-only pyproject.toml, a companion Cargo.toml).
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "galaxy.yml",
        "namespace: hda\nname: platform\nversion: \"0.0.2\"\n",
    );
    write(
        dir.path(),
        "pyproject.toml",
        "[project]\nname = \"ansible-platform-tools\"\nversion = \"0.0.2\"\n",
    );
    write(
        dir.path(),
        "Cargo.toml",
        "[package]\nname = \"helper\"\nversion = \"0.0.2\"\n",
    );
    let targets = detect_targets(
        dir.path(),
        &VerifyConfig::default(),
        Some("https://github.com/hda/ansible-platform"),
        true,
        None,
    )
    .unwrap();
    assert_eq!(names(&targets), vec!["tag"]);
}

#[test]
fn tag_only_adds_tag_for_non_github_remote() {
    // Collections are commonly hosted off GitHub (GitLab, internal Git). The
    // remote tag check uses `git ls-remote origin`, which is host-agnostic, so
    // tag-only verification must still yield the tag target for such remotes
    // rather than detecting nothing.
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "galaxy.yml",
        "namespace: hda\nname: platform\nversion: \"0.0.2\"\n",
    );
    let targets = detect_targets(
        dir.path(),
        &VerifyConfig::default(),
        Some("https://gitlab.example.com/group/ansible-roles.git"),
        true,
        None,
    )
    .unwrap();
    assert_eq!(names(&targets), vec!["tag"]);
}

#[test]
fn cli_filters_apply_only_then_skip() {
    use vership::verify::targets::filter_targets;
    let targets = vec![
        Target::Tag,
        Target::Release,
        Target::Crates {
            name: "x".to_string(),
        },
    ];
    let filtered = filter_targets(targets, Some("tag,crates"), Some("tag")).unwrap();
    assert_eq!(names(&filtered), vec!["crates"]);
}

#[test]
fn cli_filter_rejects_unknown_target() {
    use vership::verify::targets::filter_targets;
    assert!(filter_targets(vec![Target::Tag], Some("cargo"), None).is_err());
}

use httpmock::prelude::*;
use vership::verify::CheckResult;
use vership::verify::checkers;

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(5))
        .build()
}

#[test]
fn crates_found_when_exact_version_exists() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET)
            .path("/api/v1/crates/mycrate/1.2.3")
            // Identify the tool and version without account or contact details.
            .header("user-agent", concat!("vership/", env!("CARGO_PKG_VERSION")));
        then.status(200).json_body(serde_json::json!({
            "version": {"num": "1.2.3"}
        }));
    });
    let result = checkers::crates(&agent(), &server.base_url(), "mycrate", "1.2.3");
    assert_eq!(result, CheckResult::Found("1.2.3".to_string()));
}

#[test]
fn crates_not_found_on_404() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/api/v1/crates/mycrate/9.9.9");
        then.status(404);
    });
    let result = checkers::crates(&agent(), &server.base_url(), "mycrate", "9.9.9");
    assert_eq!(result, CheckResult::NotFound);
}

#[test]
fn crates_server_error_is_check_error() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/api/v1/crates/mycrate/1.2.3");
        then.status(503);
    });
    let result = checkers::crates(&agent(), &server.base_url(), "mycrate", "1.2.3");
    assert!(matches!(result, CheckResult::Error(_)));
}

#[test]
fn pypi_found_when_exact_version_exists() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/pypi/mypkg/1.2.3/json");
        then.status(200)
            .json_body(serde_json::json!({"info": {"version": "1.2.3"}}));
    });
    let result = checkers::pypi(&agent(), &server.base_url(), "mypkg", "1.2.3");
    assert_eq!(result, CheckResult::Found("1.2.3".to_string()));
}

#[test]
fn pypi_not_found_on_404() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/pypi/mypkg/9.9.9/json");
        then.status(404);
    });
    let result = checkers::pypi(&agent(), &server.base_url(), "mypkg", "9.9.9");
    assert_eq!(result, CheckResult::NotFound);
}

/// A PEP 691 body as PyPI serves it: the PEP 700 version list alongside files.
fn simple_index(versions: &[&str]) -> serde_json::Value {
    serde_json::json!({
        "meta": {"api-version": "1.1"},
        "name": "mypkg",
        "versions": versions,
        "files": [{"filename": "mypkg-1.2.2-py3-none-any.whl", "url": "https://example.invalid/w"}],
    })
}

#[test]
fn the_simple_index_answers_about_the_exact_version() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/simple/mypkg/");
        then.status(200)
            .json_body(simple_index(&["1.2.2", "1.2.3"]));
    });
    assert_eq!(
        checkers::pypi_simple(&agent(), &server.base_url(), "mypkg", "1.2.3"),
        CheckResult::Found("1.2.3".to_string())
    );
    // The same index, one version further on: present and absent have to be
    // distinguishable from the same body or neither assertion means anything.
    assert_eq!(
        checkers::pypi_simple(&agent(), &server.base_url(), "mypkg", "1.2.4"),
        CheckResult::NotFound
    );
}

#[test]
fn the_simple_index_is_asked_for_the_json_representation_installers_read() {
    // PyPI serves this URL as HTML unless the JSON representation is
    // negotiated, and caches the two separately. The mock answers only the
    // negotiated form, so a request without the header reaches the catch-all
    // and reports an error rather than quietly passing.
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET)
            .path("/simple/mypkg/")
            .header("Accept", "application/vnd.pypi.simple.v1+json");
        then.status(200).json_body(simple_index(&["1.2.3"]));
    });
    server.mock(|when, then| {
        when.method(GET).path("/simple/mypkg/");
        then.status(406);
    });
    assert_eq!(
        checkers::pypi_simple(&agent(), &server.base_url(), "mypkg", "1.2.3"),
        CheckResult::Found("1.2.3".to_string())
    );
}

#[test]
fn an_index_with_no_version_list_is_an_error_not_an_absent_version() {
    // A PEP 691 index that predates PEP 700 can answer 200 with files and no
    // `versions`. Reading that as "not published yet" would invent a fact the
    // index never stated, and would hold a release back forever.
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/simple/mypkg/");
        then.status(200).json_body(serde_json::json!({
            "meta": {"api-version": "1.0"},
            "name": "mypkg",
            "files": [{"filename": "mypkg-1.2.3-py3-none-any.whl"}],
        }));
    });
    assert!(matches!(
        checkers::pypi_simple(&agent(), &server.base_url(), "mypkg", "1.2.3"),
        CheckResult::Error(_)
    ));
}

#[test]
fn an_unknown_project_is_not_found_on_the_simple_index() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/simple/nosuchpkg/");
        then.status(404);
    });
    assert_eq!(
        checkers::pypi_simple(&agent(), &server.base_url(), "nosuchpkg", "1.2.3"),
        CheckResult::NotFound
    );
}

#[test]
fn npm_found_when_exact_version_exists() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/mypkg/1.2.3");
        then.status(200)
            .json_body(serde_json::json!({"version": "1.2.3"}));
    });
    let result = checkers::npm(&agent(), &server.base_url(), "mypkg", "1.2.3");
    assert_eq!(result, CheckResult::Found("1.2.3".to_string()));
}

#[test]
fn npm_scoped_package_path_is_encoded() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/@rvben%2fmypkg/1.2.3");
        then.status(200)
            .json_body(serde_json::json!({"version": "1.2.3"}));
    });
    let result = checkers::npm(&agent(), &server.base_url(), "@rvben/mypkg", "1.2.3");
    assert_eq!(result, CheckResult::Found("1.2.3".to_string()));
}

#[test]
fn homebrew_found_when_formula_contains_version() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET)
            .path("/rvben/homebrew-tap/HEAD/Formula/mytool.rb");
        then.status(200).body(
            "class Mytool < Formula\n  url \"https://github.com/rvben/mytool/releases/download/v1.2.3/mytool.tar.gz\"\nend\n",
        );
    });
    let result = checkers::homebrew(
        &agent(),
        &server.base_url(),
        "rvben/homebrew-tap",
        &["mytool".to_string()],
        "1.2.3",
    );
    assert_eq!(result, CheckResult::Found("1.2.3".to_string()));
}

#[test]
fn homebrew_old_version_is_found_old() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET)
            .path("/rvben/homebrew-tap/HEAD/Formula/mytool.rb");
        then.status(200)
            .body("  version \"1.2.2\"\n  url \"...v1.2.2/mytool.tar.gz\"\n");
    });
    let result = checkers::homebrew(
        &agent(),
        &server.base_url(),
        "rvben/homebrew-tap",
        &["mytool".to_string()],
        "1.2.3",
    );
    assert_eq!(result, CheckResult::FoundOld("1.2.2".to_string()));
}

#[test]
fn homebrew_found_under_second_candidate_formula_name() {
    // The clispec-cli case: the repo is `clispec-cli` but the formula is
    // `clispec.rb`. The repo-named formula 404s; the crate-named one exists.
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET)
            .path("/rvben/homebrew-tap/HEAD/Formula/clispec-cli.rb");
        then.status(404);
    });
    server.mock(|when, then| {
        when.method(GET)
            .path("/rvben/homebrew-tap/HEAD/Formula/clispec.rb");
        then.status(200)
            .body("  version \"0.2.6\"\n  url \"...v0.2.6/clispec.tar.gz\"\n");
    });
    // Probe the repo name first (404) so the 404 -> continue fallback is what
    // actually finds the crate-named formula.
    let result = checkers::homebrew(
        &agent(),
        &server.base_url(),
        "rvben/homebrew-tap",
        &["clispec-cli".to_string(), "clispec".to_string()],
        "0.2.6",
    );
    assert_eq!(result, CheckResult::Found("0.2.6".to_string()));
}

#[test]
fn homebrew_missing_formula_is_not_found() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET)
            .path("/rvben/homebrew-tap/HEAD/Formula/mytool.rb");
        then.status(404);
    });
    let result = checkers::homebrew(
        &agent(),
        &server.base_url(),
        "rvben/homebrew-tap",
        &["mytool".to_string()],
        "1.2.3",
    );
    assert_eq!(result, CheckResult::NotFound);
}

#[test]
fn homebrew_uses_the_package_version_not_unrelated_formula_text() {
    let cases = [
        (
            "pypi source and nested resource",
            r#"class Mytool < Formula
  url "https://files.pythonhosted.org/packages/abc/mytool-0.2.0.tar.gz"
  resource "playwright" do
    version "1.64.1"
    on_macos do
      url "https://example.test/playwright-1.64.1.whl"
    end
  end
end"#,
            "0.2.1",
            CheckResult::FoundOld("0.2.0".into()),
        ),
        (
            "resource is not a published package version",
            "  url \"https://example.test/mytool-0.2.0.tar.gz\"\n  resource \"dep\" do\n    version \"1.64.1\"\n  end\n",
            "1.64.1",
            CheckResult::FoundOld("0.2.0".into()),
        ),
        (
            "comments, homepage, and checksums are not source versions",
            "  # version \"0.2.1\"\n  homepage \"https://example.test/v0.2.1/\"\n  url \"https://example.test/mytool-0.2.0.tar.gz\"\n  sha256 \"0.2.1\"\n",
            "0.2.1",
            CheckResult::FoundOld("0.2.0".into()),
        ),
        (
            "explicit version takes precedence over source filename",
            "  url \"https://example.test/mytool-0.2.0.tar.gz\"\n  version '0.2.1'\n",
            "0.2.1",
            CheckResult::Found("0.2.1".into()),
        ),
        (
            "explicit version also prevents a stale source match",
            "  version \"0.2.1\"\n  url \"https://example.test/mytool-0.2.0.tar.gz\"\n",
            "0.2.0",
            CheckResult::FoundOld("0.2.1".into()),
        ),
        (
            "stable block excludes head, bottle, and method bodies",
            "  head do\n    url \"https://example.test/v0.2.1/src.tar.gz\"\n  end\n  bottle do\n    version \"0.2.1\"\n  end\n  stable do\n    url \"https://example.test/mytool-0.2.0.tar.gz\"\n  end\n  def install\n    url \"https://example.test/v0.2.1/src.tar.gz\"\n  end\n",
            "0.2.1",
            CheckResult::FoundOld("0.2.0".into()),
        ),
        (
            "platform source URLs agree",
            "  on_macos do\n    url \"https://example.test/v0.2.1/mac.tar.gz\"\n  end\n  on_linux do\n    url \"https://example.test/v0.2.1/linux.tar.gz\"\n  end\n",
            "0.2.1",
            CheckResult::Found("0.2.1".into()),
        ),
        (
            "prerelease tag retains its suffix",
            "  url \"https://example.test/archive/refs/tags/v0.2.1-rc.1.tar.gz\"\n",
            "0.2.1",
            CheckResult::FoundOld("0.2.1-rc.1".into()),
        ),
        (
            "source filename is more precise than directory series",
            "  url \"https://download.gnome.org/sources/glib/2.78/glib-2.78.3.tar.xz\"\n",
            "2.78",
            CheckResult::FoundOld("2.78.3".into()),
        ),
        (
            "git tag supplies the source version",
            "  url \"https://github.com/o/r.git\", tag: \"v1.2.3\", revision: \"abc123\"\n",
            "1.2.3",
            CheckResult::Found("1.2.3".into()),
        ),
        (
            "multiline git source arguments",
            "  url \"https://github.com/o/r.git\",\n      tag: \"v1.2.3\",\n      revision: \"abc123\"\n",
            "1.2.3",
            CheckResult::Found("1.2.3".into()),
        ),
        (
            "heredoc text is not stable metadata",
            "  desc <<~TEXT\n    version \"1.2.3\"\n  TEXT\n  url \"https://example.test/tool-1.2.2.tar.gz\"\n",
            "1.2.3",
            CheckResult::FoundOld("1.2.2".into()),
        ),
        (
            "excluded methods still track flush-left heredocs",
            "  url \"https://example.test/tool-1.2.2.tar.gz\"\n  def install\n    text = <<-EOS\nversion '1.2.3'\nEOS\n  end\n",
            "1.2.3",
            CheckResult::FoundOld("1.2.2".into()),
        ),
        (
            "quoted shift text is not a heredoc opener",
            "  desc \"maps << to >>\"\n  url \"https://example.test/tool-1.2.3.tar.gz\"\n",
            "1.2.3",
            CheckResult::Found("1.2.3".into()),
        ),
        (
            "patch data cannot declare a version",
            "  url \"https://example.test/tool-1.2.2.tar.gz\"\n__END__\n version '1.2.3'\n",
            "1.2.3",
            CheckResult::FoundOld("1.2.2".into()),
        ),
        (
            "scoped version applies to its platform only",
            "  on_macos do\n    url \"https://example.test/mac.zip\"\n    version \"1.2.3\"\n  end\n  on_linux do\n    url \"https://example.test/tool-1.2.3.tar.gz\"\n  end\n",
            "1.2.3",
            CheckResult::Found("1.2.3".into()),
        ),
        (
            "tar lz source filename is more precise than series directory",
            "  url \"https://example.test/gnu/foo/1.2/foo-1.2.3.tar.lz\"\n",
            "1.2",
            CheckResult::FoundOld("1.2.3".into()),
        ),
        (
            "explicit version normalizes a leading v",
            "  version \"v1.2.3\"\n  url \"https://example.test/mac.zip\"\n",
            "1.2.3",
            CheckResult::Found("1.2.3".into()),
        ),
        (
            "release tag excludes platform suffixes",
            "  url \"https://example.test/v1.2.3/tool-1.2.3-darwin-arm64.tar.gz\"\n",
            "1.2.3",
            CheckResult::Found("1.2.3".into()),
        ),
        (
            "inline comments cannot provide git tags",
            "  url \"https://example.test/tool-1.2.2.tar.gz\" # , tag: \"v1.2.3\"\n",
            "1.2.3",
            CheckResult::FoundOld("1.2.2".into()),
        ),
    ];
    let server = MockServer::start();
    for (index, (name, body, requested, expected)) in cases.into_iter().enumerate() {
        let formula = format!("case-{index}");
        let mock = server.mock(|when, then| {
            when.method(GET)
                .path(format!("/tap/HEAD/Formula/{formula}.rb"));
            then.status(200).body(body);
        });
        assert_eq!(
            checkers::homebrew(&agent(), &server.base_url(), "tap", &[formula], requested),
            expected,
            "{name}"
        );
        mock.assert();
    }
}

#[test]
fn homebrew_cannot_confirm_unknown_or_conflicting_source_versions() {
    let server = MockServer::start();
    for (index, body) in [
        "  url \"https://example.test/download/latest\"\n  resource \"dep\" do\n    version \"1.2.3\"\n  end\n",
        "  url \"https://example.test/mytool-#{release}.tar.gz\"\n",
        "  url \"https://example.test/mytool-1.2.3-linux-arm64.tar.gz\"\n",
        "  url \"https://github.com/o/r.git\", tag: \"v#{release}\"\n",
        "  on_macos do\n    url \"https://example.test/mac.zip\"\n    version \"1.2.3\"\n  end\n  on_linux do\n    url \"https://example.test/tool-1.2.2.tar.gz\"\n  end\n",
        "  url \"https://example.test/llvmorg-17.0.6/clang+llvm-17.0.6-x86_64-linux-gnu-ubuntu-22.04.tar.xz\"\n",
        "  url \"https://example.test/1.2/tool-1.2.3.weird\"\n",
        "  on_macos do # arm only\n    url \"https://example.test/mac.zip\"\n    version \"1.2.3\"\n  end\n  on_linux do\n    url \"https://example.test/tool-1.2.2.tar.gz\"\n  end\n",
        "  if Hardware::CPU.arm?\n    url \"https://example.test/tool-1.2.2.tar.gz\"\n  else # intel\n    url \"https://example.test/intel.zip\"\n    version \"1.2.3\"\n  end\n",
        "  url \"https://example.test/tool-1.2.2.tar.gz\"\n  version \"1.2.3\" if Hardware::CPU.arm?\n",
        "  url \"https://example.test/tool-1.2.3.tar.gz\" if OS.mac?\n",
        "  url \"https://example.test/tool-1.2.3.tar.gz\", using: :nounzip if OS.mac?\n",
        "  url \"https://example.test/tool-1.2.3.tar.gz\"\n  version Mytool::VERSION\n",
        "  url \"https://example.test/tool-1.2.3.tar.gz\"\n  version(\"1.2.3\")\n",
        "  version \"1.2.3\"\n  url MAC_URL\n",
        "  url \"https://example.test/tool-1.2.3.tar.gz\"\n  def install\n    foo(<<~A, <<~B)\n  end\n",
        "  url \"https://example.test/v1.2.3/tool.tar.gz\", tag: OTHER_TAG\n",
        "  url \"https://github.com/o/r.git\", tag: \"v1.2.3\".sub('3', '2')\n",
        "  url \"https://github.com/o/r.git\",\n      tag: \"v1.2.3\" if OS.mac?\n",
        "  url \"https://example.test/tool-1.2.3.tar.gz\"\n  version <<~EOS\n1.2.4\nEOS\n",
        "  url \"https://example.test/tool-1.2.3.tar.gz\"\n  flags <<CFLAGS\n",
        "  on_macos do\n    url \"https://example.test/v1.2.3/mac.tar.gz\"\n  end\n  on_linux do\n    url \"https://example.test/v1.2.2/linux.tar.gz\"\n  end\n",
    ].into_iter().enumerate() {
        let formula = format!("unknown-{index}");
        let mock = server.mock(|when, then| {
            when.method(GET).path(format!("/tap/HEAD/Formula/{formula}.rb"));
            then.status(200).body(body);
        });
        let result = checkers::homebrew(&agent(), &server.base_url(), "tap", &[formula], "1.2.3");
        assert!(matches!(result, CheckResult::Error(_)), "{result:?}");
        mock.assert();
    }
}

#[test]
fn ghcr_found_when_tag_manifest_exists() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET)
            .path("/token")
            .query_param("scope", "repository:rvben/myapp:pull");
        then.status(200)
            .json_body(serde_json::json!({"token": "anon-token"}));
    });
    server.mock(|when, then| {
        when.method(GET)
            .path("/v2/rvben/myapp/manifests/1.2.3")
            .header("authorization", "Bearer anon-token");
        then.status(200).json_body(serde_json::json!({}));
    });
    let result = checkers::ghcr(&agent(), &server.base_url(), "rvben/myapp", "1.2.3", None);
    assert_eq!(result, CheckResult::Found("1.2.3".to_string()));
}

#[test]
fn ghcr_falls_back_to_v_prefixed_tag() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/token");
        then.status(200)
            .json_body(serde_json::json!({"token": "anon-token"}));
    });
    server.mock(|when, then| {
        when.method(GET).path("/v2/rvben/myapp/manifests/1.2.3");
        then.status(404);
    });
    server.mock(|when, then| {
        when.method(GET).path("/v2/rvben/myapp/manifests/v1.2.3");
        then.status(200).json_body(serde_json::json!({}));
    });
    let result = checkers::ghcr(&agent(), &server.base_url(), "rvben/myapp", "1.2.3", None);
    assert_eq!(result, CheckResult::Found("v1.2.3".to_string()));
}

#[test]
fn ghcr_both_tags_missing_is_not_found() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/token");
        then.status(200)
            .json_body(serde_json::json!({"token": "anon-token"}));
    });
    server.mock(|when, then| {
        when.method(GET)
            .path_matches(regex::Regex::new("/v2/rvben/myapp/manifests/.*").unwrap());
        then.status(404);
    });
    let result = checkers::ghcr(&agent(), &server.base_url(), "rvben/myapp", "1.2.3", None);
    assert_eq!(result, CheckResult::NotFound);
}

#[test]
fn ghcr_sends_basic_auth_when_credential_present() {
    use base64::Engine;
    let server = MockServer::start();
    // The token endpoint only matches when Basic auth for the credential is sent;
    // without it the token fetch fails and the check errors (proving the cred is
    // attached). This is the private-package path that anonymous access 401s.
    let expected = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode("ghuser:ghtoken")
    );
    server.mock(|when, then| {
        when.method(GET)
            .path("/token")
            .header("authorization", &expected);
        then.status(200)
            .json_body(serde_json::json!({"token": "scoped-token"}));
    });
    server.mock(|when, then| {
        when.method(GET)
            .path("/v2/rvben/myapp/manifests/1.2.3")
            .header("authorization", "Bearer scoped-token");
        then.status(200).json_body(serde_json::json!({}));
    });
    let cred = ("ghuser".to_string(), "ghtoken".to_string());
    let result = checkers::ghcr(
        &agent(),
        &server.base_url(),
        "rvben/myapp",
        "1.2.3",
        Some(&cred),
    );
    assert_eq!(result, CheckResult::Found("1.2.3".to_string()));
}

#[test]
fn ghcr_anonymous_refusal_is_denied_not_retryable() {
    // A private package refuses the anonymous token request. Waiting cannot
    // change that, so it must not look like a transient check error.
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/token");
        then.status(401);
    });
    let result = checkers::ghcr(&agent(), &server.base_url(), "rvben/myapp", "1.2.3", None);
    match result {
        CheckResult::Denied(detail) => {
            assert!(detail.contains("HTTP 401"), "{detail}");
            assert!(detail.contains("GH_TOKEN"), "{detail}");
        }
        other => panic!("expected Denied, got {other:?}"),
    }
}

#[test]
fn ghcr_manifest_forbidden_with_credential_is_denied() {
    // A token without read:packages gets a pull token but no manifest.
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/token");
        then.status(200)
            .json_body(serde_json::json!({"token": "scoped-token"}));
    });
    server.mock(|when, then| {
        when.method(GET)
            .path_matches(regex::Regex::new("/v2/rvben/myapp/manifests/.*").unwrap());
        then.status(403);
    });
    let cred = ("ghuser".to_string(), "ghtoken".to_string());
    let result = checkers::ghcr(
        &agent(),
        &server.base_url(),
        "rvben/myapp",
        "1.2.3",
        Some(&cred),
    );
    match result {
        CheckResult::Denied(detail) => {
            assert!(detail.contains("HTTP 403"), "{detail}");
            assert!(detail.contains("read:packages"), "{detail}");
        }
        other => panic!("expected Denied, got {other:?}"),
    }
}

#[test]
fn ghcr_server_error_stays_retryable() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/token");
        then.status(503);
    });
    let result = checkers::ghcr(&agent(), &server.base_url(), "rvben/myapp", "1.2.3", None);
    assert!(matches!(result, CheckResult::Error(_)), "{result:?}");
}

#[test]
fn release_with_assets_is_found() {
    let body = serde_json::json!({"name": "v1.2.3", "assets": [{"name": "x.tar.gz"}]});
    assert_eq!(
        checkers::parse_release("1.2.3", &body),
        CheckResult::Found("1.2.3".to_string())
    );
}

#[test]
fn release_without_assets_is_error() {
    let body = serde_json::json!({"name": "v1.2.3", "assets": []});
    assert!(matches!(
        checkers::parse_release("1.2.3", &body),
        CheckResult::Error(_)
    ));
}

/// Hits real registries; run explicitly with:
/// cargo nextest run --run-ignored only -E 'test(real_registries)'
#[test]
#[ignore = "network: hits real registries"]
fn real_registries_find_published_vership() {
    let agent = checkers::default_agent();
    assert!(matches!(
        checkers::crates(&agent, checkers::CRATES_IO, "vership", "0.5.5"),
        CheckResult::Found(_)
    ));
    assert_eq!(
        checkers::crates(&agent, checkers::CRATES_IO, "vership", "99.0.0"),
        CheckResult::NotFound
    );
    assert!(matches!(
        checkers::pypi(&agent, checkers::PYPI, "vership", "0.5.5"),
        CheckResult::Found(_)
    ));
    // The shape of the real simple index, which no mock can vouch for: PyPI
    // must actually serve a PEP 700 version list for the checker to read one.
    assert!(matches!(
        checkers::pypi_simple(&agent, checkers::PYPI, "vership", "0.5.5"),
        CheckResult::Found(_)
    ));
    assert_eq!(
        checkers::pypi_simple(&agent, checkers::PYPI, "vership", "99.0.0"),
        CheckResult::NotFound
    );
}

#[test]
fn publish_to_private_registry_only_skips_crates() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "Cargo.toml",
        "[package]\nname = \"internal\"\nversion = \"1.0.0\"\npublish = [\"my-registry\"]\n",
    );
    let targets = detect_targets(
        dir.path(),
        &VerifyConfig::default(),
        Some("https://github.com/rvben/internal"),
        false,
        None,
    )
    .unwrap();
    assert!(!names(&targets).contains(&"crates"));
}

#[test]
fn publish_list_naming_crates_io_keeps_crates() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "Cargo.toml",
        "[package]\nname = \"mycrate\"\nversion = \"1.0.0\"\npublish = [\"crates-io\"]\n",
    );
    let targets = detect_targets(
        dir.path(),
        &VerifyConfig::default(),
        Some("https://github.com/rvben/mycrate"),
        false,
        None,
    )
    .unwrap();
    assert!(names(&targets).contains(&"crates"));
}

#[test]
fn homebrew_version_substring_of_newer_version_is_found_old() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET)
            .path("/rvben/homebrew-tap/HEAD/Formula/mytool.rb");
        then.status(200).body(
            "  url \"https://github.com/rvben/mytool/releases/download/v1.2.30/mytool.tar.gz\"\n",
        );
    });
    let result = checkers::homebrew(
        &agent(),
        &server.base_url(),
        "rvben/homebrew-tap",
        &["mytool".to_string()],
        "1.2.3",
    );
    assert_eq!(result, CheckResult::FoundOld("1.2.30".to_string()));
}

fn git(dir: &Path, args: &[&str]) {
    let output = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The subdirectory-wheel repo as a real git checkout with its files tracked.
fn tracked_wheel_repo(dir: &Path) {
    git(dir, &["init", "-q"]);
    wheel_from_subdirectory(dir);
    git(dir, &["add", "."]);
}

fn pypi_names(dir: &Path) -> Vec<String> {
    detect_targets(
        dir,
        &VerifyConfig::default(),
        Some("https://github.com/rvben/mytool"),
        false,
        Some("1.2.3"),
    )
    .unwrap()
    .into_iter()
    .filter_map(|t| match t {
        Target::Pypi { name } => Some(name),
        _ => None,
    })
    .collect()
}

#[test]
fn an_untracked_manifest_in_a_checkout_is_not_a_release_target() {
    // A release publishes what git holds. A scratch project sitting in the
    // working tree, ignored or merely not added, is published by nothing, and
    // checking it reports a missing package for a correct release.
    let dir = tempfile::tempdir().unwrap();
    tracked_wheel_repo(dir.path());
    write(
        dir.path(),
        "prototypes/scratch/pyproject.toml",
        "[project]\nname = \"scratch\"\ndynamic = [\"version\"]\n",
    );
    assert_eq!(pypi_names(dir.path()), vec!["mytool"]);

    // The control on the same tree: once git tracks it, it is this repo's.
    git(dir.path(), &["add", "prototypes/scratch/pyproject.toml"]);
    assert_eq!(pypi_names(dir.path()), vec!["mytool", "scratch"]);
}

#[cfg(unix)]
#[test]
fn a_symlink_to_another_project_is_not_a_release_target() {
    // A symlinked directory resolves into a different project's tree. Git can
    // track the link itself, never the manifest behind it.
    let dir = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    tracked_wheel_repo(dir.path());
    write(
        elsewhere.path(),
        "pyproject.toml",
        "[project]\nname = \"elsewhere\"\ndynamic = [\"version\"]\n",
    );
    fs::create_dir_all(dir.path().join("prototypes")).unwrap();
    std::os::unix::fs::symlink(elsewhere.path(), dir.path().join("prototypes/linked")).unwrap();
    git(dir.path(), &["add", "prototypes/linked"]);
    assert_eq!(pypi_names(dir.path()), vec!["mytool"]);
}
