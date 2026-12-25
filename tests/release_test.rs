use std::fs;
use std::path::Path;
use std::process::Command;

use assert_cmd::Command as AssertCommand;
use tempfile::TempDir;

/// Run a git command in `dir`, asserting it succeeds.
fn git(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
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

/// Initialize a hermetic git repo on `main` with signing disabled so the real
/// commit/tag steps in `vership bump` run without external prompts.
fn init_repo(dir: &Path) {
    git(dir, &["init"]);
    git(dir, &["checkout", "-b", "main"]);
    git(dir, &["config", "user.email", "test@test.com"]);
    git(dir, &["config", "user.name", "Test"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    git(dir, &["config", "tag.gpgsign", "false"]);
}

/// Drive the real `vership` binary through a release that should promote a
/// curated `## [Unreleased]` section. Exercises the production code path end to
/// end: project detection, version bump, changelog integration, commit, tag.
#[test]
fn bump_promotes_curated_unreleased_section() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    init_repo(root);

    // Gradle project: the settings script triggers detection, the properties
    // file holds the version that gets bumped.
    fs::write(
        root.join("settings.gradle.kts"),
        "rootProject.name = \"demo\"\n",
    )
    .unwrap();
    fs::write(
        root.join("gradle.properties"),
        "pluginGroup=com.example\npluginVersion=0.1.5\n",
    )
    .unwrap();

    let changelog = "\
# Changelog

## [Unreleased]

### Fixed

- hand written fix that must survive promotion

## [0.1.5] - 2026-05-01

### Added

- prior release entry
";
    fs::write(root.join("CHANGELOG.md"), changelog).unwrap();

    git(
        root,
        &[
            "add",
            "settings.gradle.kts",
            "gradle.properties",
            "CHANGELOG.md",
        ],
    );
    git(root, &["commit", "-m", "chore: initial"]);
    git(root, &["tag", "-a", "v0.1.5", "-m", "v0.1.5"]);

    // A real change to release since the last tag.
    fs::write(root.join("source.txt"), "change").unwrap();
    git(root, &["add", "source.txt"]);
    git(root, &["commit", "-m", "fix: real bug fix since release"]);

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["bump", "patch", "--skip-checks", "--no-push"])
        .assert()
        .success()
        .get_output()
        .clone();

    // The status line must reflect that curated content was promoted and name
    // the generated entry that joined it, not claim a changelog was generated
    // from commits.
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    assert!(
        stderr.contains("Promoted curated Unreleased notes (1 generated entry merged)"),
        "expected promotion status message, got stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("merged: real bug fix since release"),
        "each merged entry is listed, got stderr:\n{stderr}"
    );
    assert!(
        !stderr.contains("Generated changelog"),
        "promotion must not be reported as generation, got stderr:\n{stderr}"
    );

    // The curated content landed under the new release on disk, with the
    // generated entry for the commit it did not cover.
    let written = fs::read_to_string(root.join("CHANGELOG.md")).unwrap();
    let unreleased = written.find("## [Unreleased]").expect("unreleased heading");
    let new_release = written.find("## [0.1.6]").expect("new release heading");
    let prior = written.find("## [0.1.5]").expect("prior release heading");
    assert!(unreleased < new_release, "fresh [Unreleased] sits on top");
    assert!(new_release < prior, "new release sits above the prior one");
    let released = vership::changelog::extract_section(&written, "0.1.6").unwrap();
    assert!(
        released.contains(
            "### Fixed\n\n- hand written fix that must survive promotion\n- real bug fix since release"
        ),
        "curated entry carries into the release and the generated one follows it, got:\n{released}"
    );
    assert_eq!(
        written.matches("## [Unreleased]").count(),
        1,
        "exactly one [Unreleased] heading remains"
    );

    // The version file was bumped through the real path.
    let props = fs::read_to_string(root.join("gradle.properties")).unwrap();
    assert!(
        props.contains("pluginVersion=0.1.6"),
        "gradle.properties bumped, got:\n{props}"
    );
}

fn setup_gradle_release(root: &Path, changelog: &str) {
    init_repo(root);
    fs::write(
        root.join("settings.gradle.kts"),
        "rootProject.name = \"demo\"\n",
    )
    .unwrap();
    fs::write(root.join("gradle.properties"), "pluginVersion=0.1.5\n").unwrap();
    fs::write(root.join("CHANGELOG.md"), changelog).unwrap();
    git(
        root,
        &[
            "add",
            "settings.gradle.kts",
            "gradle.properties",
            "CHANGELOG.md",
        ],
    );
    git(root, &["commit", "-m", "chore: initial"]);
    git(root, &["tag", "-a", "v0.1.5", "-m", "v0.1.5"]);
    fs::write(root.join("source.txt"), "change").unwrap();
    git(root, &["add", "source.txt"]);
    git(root, &["commit", "-m", "fix: release fix"]);
}

#[test]
fn changelog_preview_uses_requested_level_and_curated_unbracketed_notes() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(
        root,
        "# Changelog\n\n## Unreleased\n\n### Added\n\n- curated feature\n\n## [0.1.5] - 2026-05-01\n",
    );

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["changelog", "minor"])
        .assert()
        .success()
        .get_output()
        .clone();

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("## [0.2.0]"), "got:\n{stdout}");
    assert!(stdout.contains("- curated feature"), "got:\n{stdout}");
    assert!(
        stdout.contains("### Fixed\n\n- release fix"),
        "the preview shows the generated entry the notes lack, got:\n{stdout}"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Previewing curated Unreleased notes (1 generated entry merged)"),
        "got stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("merged: release fix"),
        "got stderr:\n{stderr}"
    );
    assert!(
        Command::new("git")
            .args(["status", "--porcelain"])
            .current_dir(root)
            .output()
            .unwrap()
            .stdout
            .is_empty(),
        "preview must not mutate the repository"
    );
}

#[test]
fn changelog_preview_matches_an_interrupted_bump_target() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(root, "# Changelog\n\n");
    fs::write(root.join("gradle.properties"), "pluginVersion=0.1.6\n").unwrap();

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["changelog", "patch"])
        .assert()
        .success()
        .get_output()
        .clone();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("## [0.1.6]"), "got:\n{stdout}");
    assert!(!stdout.contains("## [0.1.7]"), "got:\n{stdout}");
}

#[test]
fn changelog_preview_shows_the_exact_curated_prepared_section() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(
        root,
        "# Changelog\n\n## [Unreleased]\n\n### Added\n\n- curated release note\n",
    );

    AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["bump", "patch", "--skip-checks", "--prepare"])
        .assert()
        .success();

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["changelog", "patch"])
        .assert()
        .success()
        .get_output()
        .clone();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("## [0.1.6]"), "got:\n{stdout}");
    assert!(stdout.contains("- curated release note"), "got:\n{stdout}");
    assert!(
        stdout.contains("### Fixed\n\n- release fix"),
        "the prepared section carries the merged generated entry, got:\n{stdout}"
    );
    assert_eq!(stdout.matches("## [0.1.6]").count(), 1);
    let written = fs::read_to_string(root.join("CHANGELOG.md")).unwrap();
    let prepared = vership::changelog::extract_section(&written, "0.1.6").unwrap();
    assert_eq!(
        stdout.trim_end(),
        prepared.trim_end(),
        "the preview is the prepared section verbatim"
    );
}

#[test]
fn bump_with_replace_policy_lists_every_generated_entry_it_drops() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(
        root,
        "# Changelog\n\n## [Unreleased]\n\n### Fixed\n\n- curated fix\n\n## [0.1.5] - 2026-05-01\n",
    );
    fs::write(
        root.join("vership.toml"),
        "[changelog]\ncurated = \"replace\"\n",
    )
    .unwrap();
    git(root, &["add", "vership.toml"]);
    git(root, &["commit", "-m", "chore: opt into replace"]);

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["bump", "patch", "--skip-checks", "--no-push"])
        .assert()
        .success()
        .get_output()
        .clone();

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(
            "Promoted curated Unreleased notes (1 generated entry replaced, changelog.curated = \"replace\")"
        ),
        "got stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("replaced: release fix"),
        "got stderr:\n{stderr}"
    );

    let written = fs::read_to_string(root.join("CHANGELOG.md")).unwrap();
    let released = vership::changelog::extract_section(&written, "0.1.6").unwrap();
    assert!(
        released.starts_with("## [0.1.6] - ")
            && released.ends_with("\n\n### Fixed\n\n- curated fix"),
        "the curated notes are the whole release, got:\n{released}"
    );
    assert!(
        !released.contains("release fix"),
        "replace drops the generated entry, got:\n{released}"
    );
}

/// A curated note that cites a commit stands in for that commit's generated
/// entry, while an uncited commit still lands, so the release ends up with
/// every change exactly once and the report accounts for both.
#[test]
fn bump_omits_the_generated_entry_a_curated_note_cites_and_reports_it() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(
        root,
        "# Changelog\n\n## [Unreleased]\n\n## [0.1.5] - 2026-05-01\n",
    );
    // Generated entries carry a commit link only when a remote is configured,
    // and the citation is matched against that link. A local bare repository
    // keeps the tag lookup off the network.
    let remote = TempDir::new().unwrap();
    git(remote.path(), &["init", "--bare"]);
    git(
        root,
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    git(root, &["push", "origin", "main", "v0.1.5"]);
    let cited = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(root)
        .output()
        .unwrap();
    let cited = String::from_utf8(cited.stdout).unwrap().trim().to_string();
    let notes = format!(
        "# Changelog\n\n## [Unreleased]\n\n### Fixed\n\n- the fix, explained by hand ({})\n\n## [0.1.5] - 2026-05-01\n",
        &cited[..7]
    );
    fs::write(root.join("CHANGELOG.md"), notes).unwrap();
    git(root, &["add", "CHANGELOG.md"]);
    git(root, &["commit", "-m", "docs: explain the fix"]);
    fs::write(root.join("source.txt"), "faster").unwrap();
    git(root, &["add", "source.txt"]);
    git(root, &["commit", "-m", "perf: skip the second pass"]);

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["bump", "patch", "--skip-checks", "--no-push"])
        .assert()
        .success()
        .get_output()
        .clone();

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(
            "Promoted curated Unreleased notes (1 generated entry merged, 1 entry already cited)"
        ),
        "got stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("merged: skip the second pass ("),
        "the uncited entry is listed as merged, got stderr:\n{stderr}"
    );
    assert!(
        stderr.contains(&format!("cited:  release fix ({})", &cited[..7])),
        "the cited entry is listed with its hash, got stderr:\n{stderr}"
    );

    let written = fs::read_to_string(root.join("CHANGELOG.md")).unwrap();
    let released = vership::changelog::extract_section(&written, "0.1.6").unwrap();
    assert!(
        released.contains(&format!(
            "### Fixed\n\n- the fix, explained by hand ({})\n\n### Performance\n\n- skip the second pass ([",
            &cited[..7]
        )),
        "the hand-written note stands alone under Fixed and the uncited commit follows in its own section, got:\n{released}"
    );
    assert_eq!(
        released.matches("release fix").count(),
        0,
        "the cited commit's generated entry stays out, got:\n{released}"
    );
}

/// A commit that carries its own Unreleased note cannot cite its own hash, so
/// the note must count as coverage on its own: the release lists the change
/// once, the commit without a note still merges, and both the preview and the
/// bump agree. No remote is configured, so hash citation cannot be what keeps
/// the duplicate out.
#[test]
fn bump_omits_the_generated_entry_whose_own_commit_wrote_its_note() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(
        root,
        "# Changelog\n\n## [Unreleased]\n\n## [0.1.5] - 2026-05-01\n",
    );
    fs::write(root.join("source.txt"), "flag").unwrap();
    fs::write(
        root.join("CHANGELOG.md"),
        "# Changelog\n\n## [Unreleased]\n\n### Added\n\n- **cli**: the flag, explained by hand\n\n## [0.1.5] - 2026-05-01\n",
    )
    .unwrap();
    git(root, &["add", "source.txt", "CHANGELOG.md"]);
    git(root, &["commit", "-m", "feat(cli): add the flag"]);

    let preview = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["changelog", "patch"])
        .assert()
        .success()
        .get_output()
        .clone();
    let previewed = String::from_utf8_lossy(&preview.stdout).to_string();

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["bump", "patch", "--skip-checks", "--no-push"])
        .assert()
        .success()
        .get_output()
        .clone();

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(
            "Promoted curated Unreleased notes (1 generated entry merged, 1 entry noted by its own commit)"
        ),
        "got stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("merged: release fix"),
        "the commit without a note is listed as merged, got stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("noted:  **cli**: add the flag"),
        "the commit that wrote its note is listed as noted, got stderr:\n{stderr}"
    );

    let written = fs::read_to_string(root.join("CHANGELOG.md")).unwrap();
    let released = vership::changelog::extract_section(&written, "0.1.6").unwrap();
    assert_eq!(
        previewed.trim(),
        released.trim(),
        "the preview shows the section the bump releases"
    );
    assert!(
        released.contains(
            "### Added\n\n- **cli**: the flag, explained by hand\n\n### Fixed\n\n- release fix"
        ),
        "the hand-written note stands alone under Added and the unnoted commit follows, got:\n{released}"
    );
    assert_eq!(
        released.matches("add the flag").count(),
        0,
        "the generated entry for the noted commit stays out, got:\n{released}"
    );
}

#[test]
fn bump_with_an_invalid_curated_policy_fails_closed() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(
        root,
        "# Changelog\n\n## [Unreleased]\n\n### Fixed\n\n- curated fix\n\n## [0.1.5] - 2026-05-01\n",
    );
    fs::write(
        root.join("vership.toml"),
        "[changelog]\ncurated = \"keep\"\n",
    )
    .unwrap();
    git(root, &["add", "vership.toml"]);
    git(root, &["commit", "-m", "chore: misspell the policy"]);

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["bump", "patch", "--skip-checks", "--no-push"])
        .assert()
        .failure()
        .get_output()
        .clone();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("changelog.curated must be merge or replace; got")
            && stderr.contains("keep"),
        "got stderr:\n{stderr}"
    );
    let unchanged = fs::read_to_string(root.join("CHANGELOG.md")).unwrap();
    assert!(
        unchanged.contains("## [Unreleased]\n\n### Fixed\n\n- curated fix"),
        "nothing may be promoted under an unknown policy, got:\n{unchanged}"
    );
}

#[test]
fn git_breaking_footer_reaches_changelog_without_buffering_full_body() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(root, "# Changelog\n\n");
    fs::write(root.join("protocol.txt"), "changed").unwrap();
    git(root, &["add", "protocol.txt"]);
    git(
        root,
        &[
            "commit",
            "-m",
            "chore: change protocol",
            "-m",
            "BREAKING CHANGE: clients must reconnect",
        ],
    );

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["bump", "patch", "--skip-checks", "--dry-run"])
        .assert()
        .success()
        .get_output()
        .clone();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Generated changelog (2 entries)"),
        "got:\n{stderr}"
    );
    assert!(stderr.contains("### Breaking Changes"), "got:\n{stderr}");
    assert!(stderr.contains("change protocol"), "got:\n{stderr}");
}

#[test]
fn include_mode_counts_non_conventional_changelog_entries() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(root, "# Changelog\n\n");
    fs::write(
        root.join("vership.toml"),
        "[changelog]\nunconventional = \"include\"\n",
    )
    .unwrap();
    git(root, &["add", "vership.toml"]);
    git(root, &["commit", "-m", "chore: configure changelog"]);
    fs::write(root.join("notes.txt"), "documented").unwrap();
    git(root, &["add", "notes.txt"]);
    git(root, &["commit", "-m", "Document operational behavior"]);

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["bump", "patch", "--skip-checks", "--dry-run"])
        .assert()
        .success()
        .get_output()
        .clone();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Generated changelog (2 entries)"),
        "got:\n{stderr}"
    );
    assert!(stderr.contains("### Other"), "got:\n{stderr}");
    assert!(
        stderr.contains("Document operational behavior"),
        "got:\n{stderr}"
    );
}

#[test]
fn unreadable_changelog_bytes_fail_without_overwrite() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(root, "# Changelog\n\n");
    let invalid = [0xff, 0xfe, 0xfd];
    fs::write(root.join("CHANGELOG.md"), invalid).unwrap();

    AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["changelog", "patch"])
        .assert()
        .failure();
    assert_eq!(fs::read(root.join("CHANGELOG.md")).unwrap(), invalid);
}

#[test]
fn preflight_checks_the_requested_release_tag() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(root, "# Changelog\n\n");
    git(root, &["tag", "-a", "v0.2.0", "-m", "occupied"]);

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["preflight", "minor"])
        .assert()
        .failure()
        .get_output()
        .clone();

    assert!(String::from_utf8_lossy(&output.stderr).contains("Tag v0.2.0 already exists"));
}

#[test]
fn preflight_rejects_untracked_files_by_default() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(root, "# Changelog\n\n");
    fs::write(root.join("forgotten.txt"), "important").unwrap();

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .arg("preflight")
        .assert()
        .failure()
        .get_output()
        .clone();

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Untracked files detected"),
        "got:\n{stderr}"
    );
    assert!(stderr.contains("forgotten.txt"), "got:\n{stderr}");
}

#[test]
fn preflight_can_explicitly_allow_untracked_files() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(root, "# Changelog\n\n");
    fs::write(
        root.join("vership.toml"),
        "[checks]\nallow_untracked = true\n",
    )
    .unwrap();
    git(root, &["add", "vership.toml"]);
    git(root, &["commit", "-m", "chore: configure release checks"]);
    fs::write(root.join("scratch.txt"), "intentional").unwrap();

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .arg("preflight")
        .assert()
        .success()
        .get_output()
        .clone();
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("untracked path(s) explicitly allowed")
    );
}

#[test]
fn legacy_library_preflight_ignores_untracked_files_and_remote_access() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(root, "# Changelog\n\n");
    fs::write(root.join("scratch.txt"), "not part of the release").unwrap();
    git(
        root,
        &[
            "remote",
            "add",
            "origin",
            "https://invalid.invalid/never.git",
        ],
    );
    let project = vership::project::detect(root, None).unwrap();
    let options = vership::checks::CheckOptions {
        expected_branch: "main".to_string(),
        run_lint: false,
        run_tests: false,
        lint_command: None,
        test_command: None,
        allow_uncommitted: false,
    };

    vership::checks::run_preflight(root, "v0.1.6", project.as_ref(), &options)
        .expect("the stable library wrapper remains local-only and tracked-only");
}

#[test]
fn resume_still_rejects_unrelated_untracked_files() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(root, "# Changelog\n\n");
    fs::write(root.join("gradle.properties"), "pluginVersion=0.1.6\n").unwrap();
    fs::write(root.join("forgotten.txt"), "not part of the release").unwrap();

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["resume", "--skip-checks", "--no-push"])
        .assert()
        .failure()
        .get_output()
        .clone();

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Untracked files detected"),
        "got:\n{stderr}"
    );
    assert!(stderr.contains("forgotten.txt"), "got:\n{stderr}");
    assert!(!tag_exists(root, "v0.1.6"));
}

#[test]
fn failed_custom_checks_preserve_diagnostics() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(root, "# Changelog\n\n");
    fs::write(
        root.join("vership.toml"),
        "[checks]\nlint = false\ntest_command = \"printf 'specific failure\\n'; exit 9\"\n",
    )
    .unwrap();
    git(root, &["add", "vership.toml"]);
    git(root, &["commit", "-m", "chore: configure checks"]);

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .arg("preflight")
        .assert()
        .failure()
        .get_output()
        .clone();
    assert!(
        output.stdout.is_empty(),
        "child diagnostics must not contaminate command stdout"
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("specific failure"));
}

#[test]
fn release_hook_and_artifact_stdout_is_routed_to_stderr() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(root, "# Changelog\n\n");
    fs::write(
        root.join("vership.toml"),
        "[hooks]\npre-bump = \"printf hook-diagnostic\"\n\n[[artifacts]]\ncommand = \"printf artifact-diagnostic\"\n",
    )
    .unwrap();
    git(root, &["add", "vership.toml"]);
    git(
        root,
        &["commit", "-m", "chore: configure release diagnostics"],
    );

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["bump", "patch", "--skip-checks", "--no-push"])
        .assert()
        .success()
        .get_output()
        .clone();

    assert!(output.stdout.is_empty(), "release stdout must remain clean");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("hook-diagnostic"), "got:\n{stderr}");
    assert!(stderr.contains("artifact-diagnostic"), "got:\n{stderr}");
}

#[test]
fn prepare_creates_a_reviewable_commit_without_a_tag() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(root, "# Changelog\n\n");

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["bump", "patch", "--skip-checks", "--prepare"])
        .assert()
        .success()
        .get_output()
        .clone();
    assert!(String::from_utf8_lossy(&output.stderr).contains("Prepared release commit for v0.1.6"));

    assert!(!tag_exists(root, "v0.1.6"));
    let message = Command::new("git")
        .args(["log", "-1", "--format=%B"])
        .current_dir(root)
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&message.stdout).contains("Vership-Release: v0.1.6"));
    assert!(
        Command::new("git")
            .args(["status", "--porcelain"])
            .current_dir(root)
            .output()
            .unwrap()
            .stdout
            .is_empty()
    );

    let preview = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["changelog", "patch"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let preview = String::from_utf8_lossy(&preview);
    assert!(preview.contains("## [0.1.6]"), "got:\n{preview}");
    assert!(!preview.contains("## [0.1.7]"), "got:\n{preview}");

    AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["release", "--skip-checks", "--no-push"])
        .assert()
        .success();
    assert!(tag_exists(root, "v0.1.6"));
}

#[test]
fn completing_a_prepared_release_does_not_replay_bump_hooks() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(root, "# Changelog\n\n");
    let marker_dir = TempDir::new().unwrap();
    let marker = marker_dir.path().join("hook-runs");
    fs::write(
        root.join("vership.toml"),
        format!(
            "[hooks]\npre-bump = \"printf x >> '{}'\"\n",
            marker.display()
        ),
    )
    .unwrap();
    git(root, &["add", "vership.toml"]);
    git(root, &["commit", "-m", "chore: configure release hook"]);

    AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["bump", "patch", "--skip-checks", "--prepare"])
        .assert()
        .success();
    assert_eq!(fs::read_to_string(&marker).unwrap(), "x");

    AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["release", "--skip-checks", "--no-push"])
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(&marker).unwrap(),
        "x",
        "completing the release must not replay pre-bump hooks"
    );
    assert!(tag_exists(root, "v0.1.6"));
}

#[test]
fn bump_retries_an_unpublished_local_tag_after_push_failure() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(root, "# Changelog\n\n");
    let remote = TempDir::new().unwrap();
    git(remote.path(), &["init", "--bare"]);
    git(
        root,
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    git(root, &["push", "origin", "main", "v0.1.5"]);

    let marker_dir = TempDir::new().unwrap();
    let marker = marker_dir.path().join("allow-second-push");
    fs::write(
        root.join("vership.toml"),
        format!(
            "[hooks]\npre-push = \"if [ -f '{}' ]; then exit 0; else touch '{}'; exit 7; fi\"\n",
            marker.display(),
            marker.display()
        ),
    )
    .unwrap();
    git(root, &["add", "vership.toml"]);
    git(root, &["commit", "-m", "chore: configure retry hook"]);

    AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["bump", "patch", "--skip-checks"])
        .assert()
        .failure();
    assert!(tag_exists(root, "v0.1.6"));
    assert!(!vership::git::remote_tag_exists(root, "v0.1.6").unwrap());

    let preview = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["changelog", "patch"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let preview = String::from_utf8_lossy(&preview);
    assert!(preview.contains("## [0.1.6]"), "got:\n{preview}");
    assert!(!preview.contains("## [0.1.7]"), "got:\n{preview}");

    let tag_before_dry_run = Command::new("git")
        .args(["rev-parse", "refs/tags/v0.1.6"])
        .current_dir(root)
        .output()
        .unwrap()
        .stdout;
    AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["bump", "patch", "--skip-checks", "--dry-run"])
        .assert()
        .success();
    let tag_after_dry_run = Command::new("git")
        .args(["rev-parse", "refs/tags/v0.1.6"])
        .current_dir(root)
        .output()
        .unwrap()
        .stdout;
    assert_eq!(tag_before_dry_run, tag_after_dry_run);
    assert!(!vership::git::remote_tag_exists(root, "v0.1.6").unwrap());

    AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["bump", "patch", "--skip-checks"])
        .assert()
        .success();
    assert!(vership::git::remote_tag_exists(root, "v0.1.6").unwrap());
    let remote_branch = Command::new("git")
        .args(["rev-parse", "refs/heads/main"])
        .current_dir(remote.path())
        .output()
        .unwrap()
        .stdout;
    let remote_tag = Command::new("git")
        .args(["rev-parse", "v0.1.6^{}"])
        .current_dir(remote.path())
        .output()
        .unwrap()
        .stdout;
    assert_eq!(remote_branch, remote_tag);
}

#[test]
fn release_without_a_new_commit_retries_an_unpublished_tag() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(root, "# Changelog\n\n");
    let remote = TempDir::new().unwrap();
    git(remote.path(), &["init", "--bare"]);
    git(
        root,
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    git(root, &["push", "origin", "main", "v0.1.5"]);

    let marker_dir = TempDir::new().unwrap();
    let marker = marker_dir.path().join("allow-second-push");
    fs::write(
        root.join("vership.toml"),
        format!(
            "[hooks]\npre-push = \"if [ -f '{}' ]; then exit 0; else touch '{}'; exit 7; fi\"\n",
            marker.display(),
            marker.display()
        ),
    )
    .unwrap();
    fs::write(root.join("gradle.properties"), "pluginVersion=0.1.6\n").unwrap();
    fs::write(
        root.join("CHANGELOG.md"),
        "# Changelog\n\n## [Unreleased]\n\n## [0.1.6] - 2026-09-01\n\n- manual release\n",
    )
    .unwrap();
    git(
        root,
        &["add", "vership.toml", "gradle.properties", "CHANGELOG.md"],
    );
    git(root, &["commit", "-m", "chore: manually prepare release"]);
    let head_before = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(root)
        .output()
        .unwrap()
        .stdout;

    AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["release", "--skip-checks"])
        .assert()
        .failure();
    assert!(tag_exists(root, "v0.1.6"));

    AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["release", "--skip-checks"])
        .assert()
        .success();
    let head_after = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(root)
        .output()
        .unwrap()
        .stdout;
    assert_eq!(
        head_before, head_after,
        "retry must not create an empty commit"
    );
    assert!(vership::git::remote_tag_exists(root, "v0.1.6").unwrap());
}

#[test]
fn manual_release_state_is_not_mistaken_for_prepare() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(root, "# Changelog\n\n");
    let marker_dir = TempDir::new().unwrap();
    let marker = marker_dir.path().join("hook-runs");
    fs::write(
        root.join("vership.toml"),
        format!(
            "[hooks]\npre-bump = \"printf x >> '{}'\"\n",
            marker.display()
        ),
    )
    .unwrap();
    fs::write(root.join("gradle.properties"), "pluginVersion=0.1.6\n").unwrap();
    fs::write(
        root.join("CHANGELOG.md"),
        "# Changelog\n\n## [Unreleased]\n\n## [0.1.6] - 2026-09-01\n\n- manual notes\n",
    )
    .unwrap();
    git(
        root,
        &["add", "vership.toml", "gradle.properties", "CHANGELOG.md"],
    );
    git(root, &["commit", "-m", "chore: manually prepare release"]);

    AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["release", "--skip-checks", "--no-push"])
        .assert()
        .success();

    assert_eq!(fs::read_to_string(marker).unwrap(), "x");
    assert!(tag_exists(root, "v0.1.6"));
}

#[test]
fn pre_bump_hook_changelog_edits_are_preserved() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(root, "# Changelog\n\n## [Unreleased]\n");
    fs::write(
        root.join("vership.toml"),
        "[hooks]\npre-bump = \"printf '\\n### Fixed\\n\\n- hook-curated note\\n' >> CHANGELOG.md\"\n",
    )
    .unwrap();
    git(root, &["add", "vership.toml"]);
    git(root, &["commit", "-m", "chore: configure changelog hook"]);

    AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["bump", "patch", "--skip-checks", "--no-push"])
        .assert()
        .success();

    let changelog = fs::read_to_string(root.join("CHANGELOG.md")).unwrap();
    let released = vership::changelog::extract_section(&changelog, "0.1.6").unwrap();
    assert!(released.contains("- hook-curated note"), "got:\n{released}");
}

/// Drive the real `vership` binary against a CHANGELOG that carries bottom
/// link-reference definitions. The inline-linked headers vership writes are
/// self-contained, so the stale `[Unreleased]:` / `[x.y.z]:` refs must be
/// stripped on disk while prose refs survive. Exercises the production path.
#[test]
fn bump_strips_stale_changelog_link_refs() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    init_repo(root);

    fs::write(
        root.join("settings.gradle.kts"),
        "rootProject.name = \"demo\"\n",
    )
    .unwrap();
    fs::write(
        root.join("gradle.properties"),
        "pluginGroup=com.example\npluginVersion=0.1.5\n",
    )
    .unwrap();

    let changelog = "\
# Changelog

## [Unreleased]

### Fixed

- curated fix

## [0.1.5] - 2026-05-01

### Added

- prior release entry

[Unreleased]: https://github.com/o/r/compare/v0.1.5...HEAD
[0.1.5]: https://github.com/o/r/releases/tag/v0.1.5
[contributing]: https://github.com/o/r/blob/main/CONTRIBUTING.md
";
    fs::write(root.join("CHANGELOG.md"), changelog).unwrap();

    git(
        root,
        &[
            "add",
            "settings.gradle.kts",
            "gradle.properties",
            "CHANGELOG.md",
        ],
    );
    git(root, &["commit", "-m", "chore: initial"]);
    git(root, &["tag", "-a", "v0.1.5", "-m", "v0.1.5"]);

    fs::write(root.join("source.txt"), "change").unwrap();
    git(root, &["add", "source.txt"]);
    git(root, &["commit", "-m", "fix: real bug fix since release"]);

    AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["bump", "patch", "--skip-checks", "--no-push"])
        .assert()
        .success();

    let written = fs::read_to_string(root.join("CHANGELOG.md")).unwrap();

    // Promotion still works through the real path.
    assert!(written.contains("- curated fix"));
    assert!(written.contains("## [0.1.6]"));

    // Stale version link-reference definitions are stripped on disk, and the
    // header that resolved through one keeps its link inline.
    assert!(
        !written.contains("[Unreleased]: https://github.com/o/r/compare/v0.1.5...HEAD"),
        "stale [Unreleased] ref must be gone, got:\n{written}"
    );
    assert!(
        !written.contains("[0.1.5]: https://github.com/o/r/releases/tag/v0.1.5"),
        "version ref must be gone, got:\n{written}"
    );
    assert!(
        written.contains("## [0.1.5](https://github.com/o/r/releases/tag/v0.1.5) - 2026-05-01"),
        "the prior header must still link to its release, got:\n{written}"
    );

    // Prose link-reference definitions survive.
    assert!(
        written.contains("[contributing]: https://github.com/o/r/blob/main/CONTRIBUTING.md"),
        "non-version ref must be preserved, got:\n{written}"
    );

    // Exactly one [Unreleased] heading remains and no trailing blank cruft.
    assert_eq!(written.matches("## [Unreleased]").count(), 1);
    assert!(written.ends_with("CONTRIBUTING.md\n"));
    assert!(!written.ends_with("\n\n"));
}

/// Bring a repo to the retag state: a completed bump (version + changelog
/// committed, tag created), then the tag deleted because the release needed
/// a fix before publishing. Returns the commit count at that state.
fn setup_committed_release_without_tag(root: &Path) -> usize {
    init_repo(root);
    fs::write(
        root.join("settings.gradle.kts"),
        "rootProject.name = \"demo\"\n",
    )
    .unwrap();
    fs::write(
        root.join("gradle.properties"),
        "pluginGroup=com.example\npluginVersion=0.1.5\n",
    )
    .unwrap();
    git(root, &["add", "settings.gradle.kts", "gradle.properties"]);
    git(root, &["commit", "-m", "chore: initial"]);
    git(root, &["tag", "-a", "v0.1.5", "-m", "v0.1.5"]);

    fs::write(root.join("source.txt"), "change").unwrap();
    git(root, &["add", "source.txt"]);
    git(root, &["commit", "-m", "fix: real bug fix since release"]);

    AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["bump", "patch", "--skip-checks", "--no-push"])
        .assert()
        .success();

    // The release was caught before publishing: delete the tag so it can be
    // re-created on a corrected HEAD (the documented retag flow).
    git(root, &["tag", "-d", "v0.1.6"]);

    commit_count(root)
}

fn commit_count(root: &Path) -> usize {
    let output = Command::new("git")
        .args(["rev-list", "--count", "HEAD"])
        .current_dir(root)
        .output()
        .expect("git runs");
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .expect("count parses")
}

fn tag_exists(root: &Path, tag: &str) -> bool {
    Command::new("git")
        .args(["rev-parse", "--verify", &format!("refs/tags/{tag}")])
        .current_dir(root)
        .output()
        .expect("git runs")
        .status
        .success()
}

/// Retag flow via `release`: everything is already committed and only the tag
/// is missing. The run must converge (exit 0, tag created) without inventing
/// a new commit or failing on the empty commit.
#[test]
fn release_retags_when_release_commit_already_exists() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    let commits_before = setup_committed_release_without_tag(root);

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["release", "--skip-checks", "--no-push"])
        .assert()
        .success()
        .get_output()
        .clone();

    assert!(tag_exists(root, "v0.1.6"), "tag must be re-created");
    assert_eq!(
        commit_count(root),
        commits_before,
        "no new commit when the release commit already exists"
    );
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    assert!(
        stderr.contains("Nothing to commit"),
        "skip must be reported, got stderr:\n{stderr}"
    );
}

/// Same state via `resume`: an interrupted run whose commit landed but whose
/// tag step never ran. Resume must finish the tag step.
#[test]
fn resume_finishes_tagging_when_commit_already_landed() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    let commits_before = setup_committed_release_without_tag(root);

    AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["resume", "--skip-checks", "--no-push"])
        .assert()
        .success();

    assert!(tag_exists(root, "v0.1.6"), "tag must be created");
    assert_eq!(
        commit_count(root),
        commits_before,
        "no new commit when resuming after the commit landed"
    );
}

/// A correction after preparation requires explicit review and refresh. The
/// refresh records the checked HEAD without replaying bump side effects.
#[test]
fn release_requires_refresh_after_fix_commit() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_committed_release_without_tag(root);

    let marker_dir = TempDir::new().unwrap();
    let hook_marker = marker_dir.path().join("replayed-hook");
    fs::write(
        root.join("vership.toml"),
        format!(
            "[hooks]\npre-bump = \"touch '{}'\"\n\n[[artifacts]]\ncommand = \"printf artifact\"\noutput = \"artifact.txt\"\n",
            hook_marker.display()
        ),
    )
    .unwrap();
    git(root, &["add", "vership.toml"]);
    git(
        root,
        &["commit", "-m", "chore: configure release side effects"],
    );

    fs::write(root.join("source.txt"), "corrected").unwrap();
    git(root, &["add", "source.txt"]);
    git(root, &["commit", "-m", "fix: correct the release"]);
    let commits_before = commit_count(root);

    let rejected = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["release", "--skip-checks", "--no-push"])
        .assert()
        .failure()
        .get_output()
        .clone();
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("HEAD advanced"));
    assert!(!tag_exists(root, "v0.1.6"));
    AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["release", "--skip-checks", "--prepare"])
        .assert()
        .success();
    AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["release", "--skip-checks", "--no-push"])
        .assert()
        .success();

    assert!(tag_exists(root, "v0.1.6"), "tag must be re-created");
    assert_eq!(
        commit_count(root),
        commits_before + 1,
        "explicit preparation refresh"
    );
    assert!(
        !hook_marker.exists(),
        "pre-bump hook must not replay after a prepared release commit"
    );
    assert!(
        !root.join("artifact.txt").exists(),
        "artifact generators must not replay after a prepared release commit"
    );

    // The tag points at the corrected HEAD, not the original bump commit.
    let tag_target = Command::new("git")
        .args(["rev-parse", "v0.1.6^{commit}"])
        .current_dir(root)
        .output()
        .expect("git runs");
    let head = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(root)
        .output()
        .expect("git runs");
    assert_eq!(
        String::from_utf8_lossy(&tag_target.stdout),
        String::from_utf8_lossy(&head.stdout),
        "tag must point at the corrected HEAD"
    );
}

/// Stand up a committed Ansible collection repo (galaxy.yml only) with one
/// unreleased conventional commit, ready for a bump.
fn setup_ansible_collection(root: &Path, galaxy: &str) {
    init_repo(root);
    fs::write(root.join("galaxy.yml"), galaxy).unwrap();
    git(root, &["add", "galaxy.yml"]);
    git(root, &["commit", "-m", "chore: initial"]);

    fs::write(root.join("roles.txt"), "a role").unwrap();
    git(root, &["add", "roles.txt"]);
    git(root, &["commit", "-m", "feat: add a role"]);
}

/// `vership status --output json` on a galaxy.yml-only repo reports the
/// Ansible-collection type, the version from galaxy.yml, and the FQCN.
#[test]
fn ansible_status_reports_type_version_and_fqcn() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_ansible_collection(root, "namespace: hda\nname: platform\nversion: \"0.0.2\"\n");

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["status", "--output", "json"])
        .assert()
        .success()
        .get_output()
        .clone();

    let json: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("status emits valid json");
    assert_eq!(json["project_type"], "Ansible Collection");
    assert_eq!(json["current_version"], "0.0.2");
    assert_eq!(json["name"], "hda.platform");
}

/// `bump patch --dry-run` previews 0.0.2 -> 0.0.3 and mutates nothing: the
/// galaxy.yml is untouched and no tag is created.
#[test]
fn ansible_bump_patch_dry_run_makes_no_changes() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    let galaxy = "namespace: hda\nname: platform\nversion: \"0.0.2\"\n";
    setup_ansible_collection(root, galaxy);

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["bump", "patch", "--dry-run", "--skip-checks", "--no-push"])
        .assert()
        .success()
        .get_output()
        .clone();

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("0.0.2") && stderr.contains("0.0.3"),
        "dry run previews the version transition, got:\n{stderr}"
    );
    assert!(stderr.contains("Dry run"), "dry run is announced");

    // Nothing changed on disk or in git.
    assert_eq!(fs::read_to_string(root.join("galaxy.yml")).unwrap(), galaxy);
    assert!(!root.join("CHANGELOG.md").exists());
    assert!(!tag_exists(root, "v0.0.3"));
}

/// A check that leaves files behind, such as a build folder the repository does
/// not ignore, stops the release while no release file is written yet.
#[test]
fn a_check_that_leaves_changes_stops_the_release_before_it_writes() {
    let galaxy = "namespace: hda\nname: platform\nversion: \"0.0.2\"\n";
    for (check, changed, status) in [
        (
            "mkdir -p out && touch out/log",
            "out/log",
            "?? .gitignore\n?? out/\n",
        ),
        (
            "echo more >> roles.txt",
            "roles.txt",
            " M roles.txt\n?? .gitignore\n",
        ),
    ] {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        setup_ansible_collection(root, galaxy);
        fs::write(
            root.join("vership.toml"),
            format!("[checks]\nlint_command = \"{check}\"\nallow_untracked = true\n"),
        )
        .unwrap();
        git(root, &["add", "vership.toml"]);
        git(root, &["commit", "-m", "chore: configure the release"]);
        // A file that was there before the checks is not theirs.
        fs::write(root.join(".gitignore"), "").unwrap();

        let output = AssertCommand::cargo_bin("vership")
            .unwrap()
            .current_dir(root)
            .args(["bump", "patch", "--no-push"])
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{check}: {stderr}");
        assert!(
            stderr.contains("the release checks changed") && stderr.contains(changed),
            "{check}: {stderr}"
        );
        assert_eq!(fs::read_to_string(root.join("galaxy.yml")).unwrap(), galaxy);
        let found = Command::new("git")
            .args(["status", "--porcelain"])
            .current_dir(root)
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&found.stdout), status, "{check}");
        assert!(!tag_exists(root, "v0.0.3"));
    }
}

/// A real `bump patch` rewrites only the version line (quotes preserved),
/// generates CHANGELOG.md, commits, and tags v0.0.3 (no push).
#[test]
fn ansible_bump_patch_rewrites_single_line_and_tags() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    let galaxy = "# managed by vership\nnamespace: hda\nname: platform\nversion: \"0.0.2\"\nreadme: README.md\n";
    setup_ansible_collection(root, galaxy);

    AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["bump", "patch", "--skip-checks", "--no-push"])
        .assert()
        .success();

    // Only the version line changed; quoting, comments, and key order intact.
    let written = fs::read_to_string(root.join("galaxy.yml")).unwrap();
    assert_eq!(
        written,
        "# managed by vership\nnamespace: hda\nname: platform\nversion: \"0.0.3\"\nreadme: README.md\n"
    );

    // Changelog generated and tag created with the v prefix.
    let changelog = fs::read_to_string(root.join("CHANGELOG.md")).unwrap();
    assert!(changelog.contains("## [0.0.3]"));
    assert!(tag_exists(root, "v0.0.3"), "tag v0.0.3 must be created");
}

/// Resuming an interrupted Ansible bump (galaxy.yml written but never
/// committed) must commit the bumped manifest so the tag points at a tree whose
/// galaxy.yml equals the tag. A collection is installed by git ref, so a tag
/// whose galaxy.yml carries the prior version would ship the wrong version.
#[test]
fn ansible_resume_commits_uncommitted_manifest_so_tag_matches() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    init_repo(root);
    fs::write(
        root.join("galaxy.yml"),
        "namespace: hda\nname: platform\nversion: \"0.0.2\"\n",
    )
    .unwrap();
    git(root, &["add", "galaxy.yml"]);
    git(root, &["commit", "-m", "chore: initial"]);
    git(root, &["tag", "-a", "v0.0.2", "-m", "v0.0.2"]);
    fs::write(root.join("roles.txt"), "a role").unwrap();
    git(root, &["add", "roles.txt"]);
    git(root, &["commit", "-m", "feat: add a role"]);

    // Simulate an interrupted bump: the version is written to disk but the
    // commit never happened, leaving galaxy.yml dirty at the new version.
    fs::write(
        root.join("galaxy.yml"),
        "namespace: hda\nname: platform\nversion: \"0.0.3\"\n",
    )
    .unwrap();

    AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["resume", "--skip-checks", "--no-push"])
        .assert()
        .success();

    assert!(tag_exists(root, "v0.0.3"), "tag v0.0.3 must be created");

    // The tagged tree's galaxy.yml must carry the released version.
    let tagged = Command::new("git")
        .args(["show", "v0.0.3:galaxy.yml"])
        .current_dir(root)
        .output()
        .expect("git runs");
    let tagged = String::from_utf8_lossy(&tagged.stdout);
    assert!(
        tagged.contains("version: \"0.0.3\""),
        "tagged galaxy.yml must be at 0.0.3, got:\n{tagged}"
    );

    // No bumped manifest left stranded in the working tree.
    let status = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(root)
        .output()
        .expect("git runs");
    assert!(
        String::from_utf8_lossy(&status.stdout).trim().is_empty(),
        "working tree must be clean after resume"
    );
}

/// `minor` and `major` bumps from 0.0.2 produce 0.1.0 and 1.0.0.
#[test]
fn ansible_bump_minor_and_major() {
    for (level, expected_version, expected_tag) in
        [("minor", "0.1.0", "v0.1.0"), ("major", "1.0.0", "v1.0.0")]
    {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        setup_ansible_collection(root, "namespace: hda\nname: platform\nversion: \"0.0.2\"\n");

        AssertCommand::cargo_bin("vership")
            .unwrap()
            .current_dir(root)
            .args(["bump", level, "--skip-checks", "--no-push"])
            .assert()
            .success();

        let written = fs::read_to_string(root.join("galaxy.yml")).unwrap();
        assert!(
            written.contains(&format!("version: \"{expected_version}\"")),
            "{level} bump should yield {expected_version}, got:\n{written}"
        );
        assert!(
            tag_exists(root, expected_tag),
            "tag {expected_tag} must exist"
        );
    }
}

/// Resuming an interrupted bump must stage configured `[[version_files]]`, not
/// just the manifest. An interrupted run leaves a version_file (here README)
/// bumped on disk but uncommitted; if resume omits it, the tagged tree carries
/// the manifest at the new version but README at the old one - an internally
/// inconsistent release. Project type is irrelevant (the version_files step is
/// shared), so a Gradle project keeps the test free of a cargo invocation.
#[test]
fn resume_stages_configured_version_files() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    init_repo(root);

    fs::write(
        root.join("settings.gradle.kts"),
        "rootProject.name = \"demo\"\n",
    )
    .unwrap();
    fs::write(root.join("gradle.properties"), "pluginVersion=0.1.0\n").unwrap();
    fs::write(root.join("README.md"), "Install demo (rev v0.1.0).\n").unwrap();
    fs::write(
        root.join("vership.toml"),
        "[[version_files]]\nglob = \"README.md\"\nsearch = \"v{prev}\"\nreplace = \"v{version}\"\n",
    )
    .unwrap();
    fs::write(root.join("CHANGELOG.md"), "# Changelog\n\n").unwrap();
    git(
        root,
        &[
            "add",
            "settings.gradle.kts",
            "gradle.properties",
            "README.md",
            "vership.toml",
            "CHANGELOG.md",
        ],
    );
    git(root, &["commit", "-m", "chore: initial"]);
    git(root, &["tag", "-a", "v0.1.0", "-m", "v0.1.0"]);
    fs::write(root.join("source.txt"), "change").unwrap();
    git(root, &["add", "source.txt"]);
    git(root, &["commit", "-m", "fix: real bug fix since release"]);

    // Simulate an interrupted bump: manifest, the README version_file, and the
    // changelog are written to disk at the new version but never committed.
    fs::write(root.join("gradle.properties"), "pluginVersion=0.1.1\n").unwrap();
    fs::write(root.join("README.md"), "Install demo (rev v0.1.1).\n").unwrap();
    fs::write(
        root.join("CHANGELOG.md"),
        "# Changelog\n\n## [0.1.1] - 2026-01-01\n\n### Fixed\n\n- real bug fix since release\n",
    )
    .unwrap();

    AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["resume", "--skip-checks", "--no-push"])
        .assert()
        .success();

    assert!(tag_exists(root, "v0.1.1"), "tag v0.1.1 must be created");

    // The tagged tree's README (a configured version_file) must carry the
    // released version, not the prior one.
    let tagged = Command::new("git")
        .args(["show", "v0.1.1:README.md"])
        .current_dir(root)
        .output()
        .expect("git runs");
    let tagged = String::from_utf8_lossy(&tagged.stdout);
    assert!(
        tagged.contains("v0.1.1"),
        "tagged README must be at v0.1.1, got:\n{tagged}"
    );

    // No bumped version file left stranded in the working tree.
    let status = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(root)
        .output()
        .expect("git runs");
    assert!(
        String::from_utf8_lossy(&status.stdout).trim().is_empty(),
        "working tree must be clean after resume"
    );
}

fn commit_as(root: &Path, author: &str, message: &str) {
    fs::write(root.join("source.txt"), message).unwrap();
    git(root, &["add", "source.txt"]);
    git(root, &["commit", "--author", author, "-m", message]);
}

fn run_vership(root: &Path, args: &[&str]) -> (String, String) {
    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(args)
        .assert()
        .success()
        .get_output()
        .clone();
    (
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

fn setup_contributions(root: &Path) {
    setup_gradle_release(root, "# Changelog\n\n## [Unreleased]\n");
    commit_as(
        root,
        "Ada <1+ada@users.noreply.github.com>",
        "feat: add export\n\nBody.\n\nCo-authored-by: Cy <cy@users.noreply.github.com>\nCo-authored-by: Claude <noreply@example.com>",
    );
    commit_as(root, "Bob <bob@example.com>", "fix: handle empty input");
}

#[test]
fn contributors_are_credited_in_the_preview_and_the_release() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_contributions(root);
    fs::write(
        root.join("vership.toml"),
        "[changelog]\ncontributors = true\n",
    )
    .unwrap();
    git(root, &["add", "vership.toml"]);
    git(root, &["commit", "-m", "chore: credit contributors"]);

    let entry = "- add export by [@ada](https://github.com/ada) and [@cy](https://github.com/cy)\n";
    let (preview, stderr) = run_vership(root, &["changelog"]);
    assert!(preview.contains(entry), "got:\n{preview}");
    assert!(preview.contains("- release fix\n"), "got:\n{preview}");
    assert!(
        stderr.contains("no GitHub login found for Bob"),
        "got:\n{stderr}"
    );
    assert_eq!(stderr.matches("Warning").count(), 1, "got:\n{stderr}");

    let (_, stderr) = run_vership(root, &["bump", "patch", "--skip-checks", "--no-push"]);
    let released = fs::read_to_string(root.join("CHANGELOG.md")).unwrap();
    assert!(released.contains(entry), "got:\n{released}");
    assert!(
        stderr.contains("no GitHub login found for Bob"),
        "got:\n{stderr}"
    );
    assert!(!format!("{released}{stderr}").contains("bob@example.com"));
}

#[test]
fn contributors_are_not_credited_by_default() {
    let dir = TempDir::new().unwrap();
    setup_contributions(dir.path());
    let (preview, stderr) = run_vership(dir.path(), &["changelog"]);
    assert!(preview.contains("- add export\n"), "got:\n{preview}");
    assert!(!format!("{preview}{stderr}").contains("ada"));
    assert!(!stderr.contains("Warning"), "got:\n{stderr}");
}

/// A contributor's own Unreleased note replaces the generated entry, so the
/// credit that entry carried has to be asked for instead.
#[test]
fn a_curated_note_without_the_credit_is_reported() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_gradle_release(root, "# Changelog\n\n## [Unreleased]\n");
    let note = |text: &str| format!("# Changelog\n\n## [Unreleased]\n\n### Added\n\n- {text}\n");
    fs::write(root.join("CHANGELOG.md"), note("export to CSV")).unwrap();
    git(root, &["add", "CHANGELOG.md"]);
    commit_as(
        root,
        "Ada <1+ada@users.noreply.github.com>",
        "feat: add export",
    );
    fs::write(
        root.join("vership.toml"),
        "[changelog]\ncontributors = true\n",
    )
    .unwrap();

    let (_, stderr) = run_vership(root, &["changelog"]);
    assert!(stderr.contains("do not credit @ada"), "got:\n{stderr}");

    fs::write(root.join("CHANGELOG.md"), note("export to CSV, by @ada")).unwrap();
    let (_, stderr) = run_vership(root, &["changelog"]);
    assert!(!stderr.contains("Warning"), "got:\n{stderr}");
}

/// Refreshing a prepared release credits the contributions that arrived after
/// it and keeps the entries already written, without duplicating either.
#[test]
fn refreshing_a_prepared_release_credits_later_contributions() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_contributions(root);
    fs::write(
        root.join("vership.toml"),
        "[changelog]\ncontributors = true\n",
    )
    .unwrap();
    git(root, &["add", "vership.toml"]);
    git(root, &["commit", "-m", "chore: credit contributors"]);
    run_vership(root, &["bump", "patch", "--skip-checks", "--prepare"]);
    commit_as(
        root,
        "Dee <4+dee@users.noreply.github.com>",
        "fix: handle tabs",
    );

    let (_, stderr) = run_vership(root, &["release", "--skip-checks", "--prepare"]);
    assert!(!stderr.contains("Warning"), "got:\n{stderr}");
    let refreshed = fs::read_to_string(root.join("CHANGELOG.md")).unwrap();
    for entry in [
        "- handle tabs by [@dee](https://github.com/dee)\n",
        "- add export by [@ada](https://github.com/ada) and [@cy](https://github.com/cy)\n",
    ] {
        assert_eq!(refreshed.matches(entry).count(), 1, "got:\n{refreshed}");
    }

    run_vership(root, &["release", "--skip-checks", "--no-push"]);
    assert_eq!(
        fs::read_to_string(root.join("CHANGELOG.md")).unwrap(),
        refreshed
    );
}

/// Stand up a committed Blood workspace of two libraries with one unreleased
/// conventional commit, ready for a bump. `dep` goes into the first one's `deps`.
fn setup_blood_workspace(root: &Path, dep: &str) {
    init_repo(root);
    for (path, content) in [
        (
            "workspace.blood",
            "Workspace { members: [\"rtc\", \"openssl\"] }\n".to_string(),
        ),
        (
            "rtc/package.blood",
            format!(
                "/// The library.\nPackage {{\n    name: \"rtc\"\n    version: \"0.1.0\"\n    deps: [{dep}]\n}}\n"
            ),
        ),
        (
            "openssl/package.blood",
            "Package {\n    name: \"rtc.openssl\"\n    version: \"0.1.0\"\n}\n".to_string(),
        ),
    ] {
        fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
        fs::write(root.join(path), content).unwrap();
        git(root, &["add", path]);
    }
    git(root, &["commit", "-m", "chore: initial"]);
    git(root, &["tag", "-a", "v0.1.0", "-m", "v0.1.0"]);
    fs::write(root.join("rtc/a.blood"), "namespace rtc\n").unwrap();
    git(root, &["add", "rtc/a.blood"]);
    git(root, &["commit", "-m", "feat: add a namespace"]);
}

/// A bump moves both libraries, and the tag holds both manifests at its version:
/// others fetch either package by that tag.
#[test]
fn blood_bump_tags_every_versioned_member_at_the_new_version() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    setup_blood_workspace(root, "");

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["status", "--output", "json"])
        .assert()
        .success()
        .get_output()
        .clone();
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["project_type"], "Blood");
    assert_eq!(json["current_version"], "0.1.0");

    AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .args(["bump", "patch", "--skip-checks", "--no-push"])
        .assert()
        .success();

    for manifest in ["rtc/package.blood", "openssl/package.blood"] {
        let tagged = Command::new("git")
            .args(["show", &format!("v0.1.1:{manifest}")])
            .current_dir(root)
            .output()
            .unwrap();
        let tagged = String::from_utf8_lossy(&tagged.stdout).into_owned();
        assert!(
            tagged.contains("version: \"0.1.1\""),
            "{manifest}: {tagged}"
        );
    }
    let status = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(root)
        .output()
        .unwrap();
    assert!(status.stdout.is_empty(), "nothing is left uncommitted");
}

/// Run `vership bump patch` with a `blood` that records its arguments and fails on
/// `failing`. Returns whether the bump succeeded, and the recorded commands.
#[cfg(unix)]
fn blood_bump_with_fake_compiler(root: &Path, failing: &str, args: &[&str]) -> (bool, Vec<String>) {
    use std::os::unix::fs::PermissionsExt;

    let bin = TempDir::new().unwrap();
    let log = bin.path().join("log");
    let blood = bin.path().join("blood");
    fs::write(
        &blood,
        format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\n[ \"$*\" != '{failing}' ]\n",
            log.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&blood, fs::Permissions::from_mode(0o755)).unwrap();
    let mut path = vec![bin.path().to_path_buf()];
    path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));

    let output = AssertCommand::cargo_bin("vership")
        .unwrap()
        .current_dir(root)
        .env("PATH", std::env::join_paths(path).unwrap())
        .args(["bump", "patch", "--no-push"])
        .args(args)
        .output()
        .unwrap();
    let commands = fs::read_to_string(log).unwrap_or_default();
    (
        output.status.success(),
        commands.lines().map(str::to_owned).collect(),
    )
}

#[cfg(unix)]
#[test]
fn blood_checks_run_the_compiler_and_stop_at_a_failure() {
    let external =
        r#"Dep { name: "d", source: .Git { url: "https://example.com/d.git", tag: "v1.0.0" } }"#;
    let official = r#"Dep { name: "csv", source: .Blood }"#;
    let cases = [
        ("", "", &[][..], true, vec!["check", "lint", "test"]),
        ("", "check", &[], false, vec!["check"]),
        ("", "lint", &[], false, vec!["check", "lint"]),
        ("", "test", &[], false, vec!["check", "lint", "test"]),
        ("", "", &["--skip-checks"], true, vec![]),
        (external, "", &["--skip-checks"], true, vec!["pkg fetch"]),
        (official, "", &["--skip-checks"], true, vec!["pkg fetch"]),
        (external, "pkg fetch", &[], false, vec!["pkg fetch"]),
    ];
    std::thread::scope(|scope| {
        for (dep, failing, args, succeeds, commands) in cases {
            scope.spawn(move || {
                let case = format!("failing: {failing:?}, args: {args:?}, dep: {dep}");
                let dir = TempDir::new().unwrap();
                setup_blood_workspace(dir.path(), dep);
                let (succeeded, ran) = blood_bump_with_fake_compiler(dir.path(), failing, args);
                assert_eq!(ran, commands, "{case}");
                assert_eq!(succeeded, succeeds, "{case}");
                assert_eq!(tag_exists(dir.path(), "v0.1.1"), succeeds, "{case}");
            });
        }
    });
}
