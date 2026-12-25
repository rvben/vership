use std::fs;
use std::path::{Path, PathBuf};

use semver::Version;
use tempfile::TempDir;
use vership::project::ProjectType;
use vership::project::blood::BloodProject;

const QR: &str = "/// `qr`: turns text into the squares of a QR code.\nPackage {\n    name: \"qr\"\n    version: \"0.1.0\" // follows the tag\n    src: \".\"\n    caps: []\n    deps: []\n}\n";

fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn read(root: &Path, path: &str) -> String {
    fs::read_to_string(root.join(path)).unwrap()
}

fn package(name: &str, version: Option<&str>) -> String {
    let version = version
        .map(|v| format!(", version: \"{v}\""))
        .unwrap_or_default();
    format!("Package {{ name: \"{name}\"{version}, src: \".\" }}\n")
}

/// A repository holding the given files.
fn repo(files: &[(&str, &str)]) -> TempDir {
    let dir = TempDir::new().unwrap();
    for (path, content) in files {
        write(dir.path(), path, content);
    }
    dir
}

fn read_version(dir: &TempDir) -> Result<Version, String> {
    BloodProject::new()
        .read_version(dir.path())
        .map_err(|e| e.to_string())
}

fn version_of(manifest: &str) -> Result<Version, String> {
    read_version(&repo(&[("package.blood", manifest)]))
}

fn release_files(dir: &TempDir) -> Vec<PathBuf> {
    BloodProject::new().release_files(dir.path()).unwrap()
}

#[test]
fn blood_identity() {
    let project = BloodProject::new();
    assert_eq!(project.name(), "Blood");
    assert!(!project.is_tag_versioned());
    // Blood has no package registry: others add a package by its Git tag.
    assert!(project.publishes_only_git_tag());
}

#[test]
fn reads_the_version_of_a_single_package() {
    assert_eq!(version_of(QR).unwrap(), Version::new(0, 1, 0));
}

/// Every spelling here is accepted by the Blood compiler.
#[test]
fn reads_every_spelling_the_compiler_accepts() {
    for manifest in [
        "Package { name: \"a\", version: \"1.2.3\", src: \".\" }\n",
        "Package { name: \"a\", version  :  \"1.2.3\", src: \".\" }\n",
        "Package { name: \"a\", version:\n   // why \"9.9.9\" }\n   \"1.2.3\", src: \".\" }\n",
        "Package { name: \"a\", version: r\"1.2.3\", src: \".\" }\n",
        "Package { name: \"a\", version: r#\"1.2.3\"#, src: \".\" }\n",
        "Package {\r\n    name: \"a\"\r\n    version: \"1.2.3\"\r\n}\r\n",
        "\u{feff}Package { name: \"a\", version: \"1.2.3\" }\n",
        "// version: \"9.9.9\"\nPackage {\n    /// version: \"9.9.9\"\n    name: \"a\"\n    version: \"1.2.3\"\n}\n",
    ] {
        assert_eq!(
            version_of(manifest).unwrap().to_string(),
            "1.2.3",
            "{manifest}"
        );
    }
    assert_eq!(
        version_of("Package { name: \"a\", version: \"1.2.3-rc.1+b5\" }")
            .unwrap()
            .to_string(),
        "1.2.3-rc.1+b5"
    );
}

/// Only the package's own field counts, not the same word in a nested value, a
/// string or a comment.
#[test]
fn ignores_a_version_that_is_not_the_packages_own() {
    let manifest = "Package {\n    name: \"a\"\n    deps: [Dep { name: \"b\", version: \"9.9.9\" }]\n    ffi: Ffi { common: Link { c_flags: [\"-DQ=\\\"\", \"version: \\\"8.8.8\\\"\", r#\"version: \"7.7.7\"\"#] } }\n    version: \"1.2.3\"\n}\n";
    assert_eq!(version_of(manifest).unwrap().to_string(), "1.2.3");

    let without = manifest.replace("    version: \"1.2.3\"\n", "");
    let error = version_of(&without).unwrap_err();
    assert!(error.contains("no version"), "{error}");
}

#[test]
fn refuses_a_version_that_is_not_semver_and_names_the_file() {
    // The compiler accepts any text as a version, so nothing else catches this.
    for bad in ["banana", "1.2", "", "v1.2.3", "1.\\u{32}.3"] {
        let error = version_of(&package("a", Some(bad))).unwrap_err();
        assert!(
            error.contains("package.blood") && error.contains(bad),
            "'{bad}': {error}"
        );
    }
}

#[test]
fn a_manifest_that_cannot_be_read_is_an_error() {
    for bad in [
        "",
        "Workspace { members: [] }",
        "Package { name: \"a\", version: \"1.2.3\"",
        "Package { name: \"a, version: 1.2.3 }\n",
        "Package { name: r#\"a\", version: \"1.2.3\" }",
        "Package { name: \"a\", version: 123 }",
        "Package { name: \"a\", version: \"1.2.3\", version: \"1.2.4\" }",
    ] {
        let error = version_of(bad).unwrap_err();
        assert!(error.contains("package.blood"), "{bad:?}: {error}");
        assert!(!error.contains("no version"), "{bad:?}: {error}");
    }
}

#[test]
fn write_changes_only_the_version() {
    let dir = repo(&[("package.blood", QR)]);
    let project = BloodProject::new();
    project
        .write_version(dir.path(), &Version::new(0, 1, 1))
        .unwrap();

    assert_eq!(
        read(dir.path(), "package.blood"),
        QR.replace("\"0.1.0\"", "\"0.1.1\"")
    );
    assert_eq!(project.modified_files(), [PathBuf::from("package.blood")]);
    assert_eq!(read_version(&dir).unwrap(), Version::new(0, 1, 1));
}

#[test]
fn write_keeps_the_spelling() {
    for (before, after) in [
        (
            "Package { version: r#\"1.2.3\"#, name: \"1.2.3\" }",
            "Package { version: r#\"2.0.0\"#, name: \"1.2.3\" }",
        ),
        (
            "Package {\r\n  version : \"1.2.3\"\r\n}\r\n",
            "Package {\r\n  version : \"2.0.0\"\r\n}\r\n",
        ),
        (
            "\u{feff}/// \u{e9}\u{1f600}\nPackage { version: \"1.2.3\" }",
            "\u{feff}/// \u{e9}\u{1f600}\nPackage { version: \"2.0.0\" }",
        ),
    ] {
        let dir = repo(&[("package.blood", before)]);
        BloodProject::new()
            .write_version(dir.path(), &Version::new(2, 0, 0))
            .unwrap();
        assert_eq!(read(dir.path(), "package.blood"), after);
    }
}

/// The layout of a repository with two libraries, tests and an example: one tag
/// releases both libraries.
fn two_libraries(second: &str) -> TempDir {
    repo(&[
        (
            "workspace.blood",
            "/// \"notes\"\nWorkspace {\n    toolchain: \"0.0.21\"\n    members: [\"rtc\", \"openssl\", \"check\"]\n}\n",
        ),
        ("rtc/package.blood", &package("rtc", Some("0.1.0"))),
        (
            "openssl/package.blood",
            &package("rtc.openssl", Some(second)),
        ),
        ("check/package.blood", &package("check", None)),
        (
            "unlisted/package.blood",
            &package("unlisted", Some("7.0.0")),
        ),
    ])
}

#[test]
fn a_workspace_moves_all_its_versioned_members_together() {
    let dir = two_libraries("0.1.0");
    assert_eq!(read_version(&dir).unwrap(), Version::new(0, 1, 0));

    let expected = [
        PathBuf::from("openssl/package.blood"),
        PathBuf::from("rtc/package.blood"),
    ];
    assert_eq!(release_files(&dir), expected);

    let project = BloodProject::new();
    project
        .write_version(dir.path(), &Version::new(0, 2, 0))
        .unwrap();
    assert_eq!(project.modified_files(), expected);
    assert_eq!(
        read(dir.path(), "rtc/package.blood"),
        package("rtc", Some("0.2.0"))
    );
    assert_eq!(
        read(dir.path(), "openssl/package.blood"),
        package("rtc.openssl", Some("0.2.0"))
    );
    assert_eq!(
        read(dir.path(), "check/package.blood"),
        package("check", None)
    );
    assert_eq!(
        read(dir.path(), "unlisted/package.blood"),
        package("unlisted", Some("7.0.0"))
    );
}

#[test]
fn members_with_different_versions_are_an_error_that_changes_nothing() {
    let dir = two_libraries("0.2.0");
    let error = read_version(&dir).unwrap_err();
    for part in [
        "rtc/package.blood 0.1.0",
        "openssl/package.blood 0.2.0",
        "[projects]",
    ] {
        assert!(error.contains(part), "missing {part}: {error}");
    }

    assert!(
        BloodProject::new()
            .write_version(dir.path(), &Version::new(0, 3, 0))
            .is_err()
    );
    assert_eq!(
        read(dir.path(), "rtc/package.blood"),
        package("rtc", Some("0.1.0"))
    );
}

/// A registered project has its own `vership.toml`, and its own tags.
#[test]
fn a_member_with_its_own_vership_toml_is_released_separately() {
    let dir = two_libraries("0.2.0");
    write(dir.path(), "openssl/vership.toml", "[project]\n");
    assert_eq!(read_version(&dir).unwrap(), Version::new(0, 1, 0));
    assert_eq!(release_files(&dir), [PathBuf::from("rtc/package.blood")]);

    // Selected by itself, the member is a single package.
    assert_eq!(
        BloodProject::new()
            .read_version(&dir.path().join("openssl"))
            .unwrap(),
        Version::new(0, 2, 0)
    );
}

/// The root's own `vership.toml` does not make the root package separate.
#[test]
fn a_package_at_the_root_of_a_workspace_is_a_member_by_its_dot() {
    let dir = repo(&[
        (
            "workspace.blood",
            "Workspace { members: [\".\", \"check\"] }",
        ),
        ("vership.toml", "[project]\n"),
        ("package.blood", QR),
        ("check/package.blood", &package("check", None)),
    ]);
    assert_eq!(read_version(&dir).unwrap(), Version::new(0, 1, 0));
    assert_eq!(release_files(&dir), [PathBuf::from("package.blood")]);

    // A package the workspace does not list is not part of it.
    write(
        dir.path(),
        "workspace.blood",
        "Workspace { members: [\"check\"] }",
    );
    assert!(read_version(&dir).unwrap_err().contains("no version"));
}

/// Each expectation is what `blood test --list` of Blood 0.0.21 covers.
#[test]
fn member_patterns_match_what_the_compiler_matches() {
    for (members, expected) in [
        (r#""pkg/*""#, vec!["pkg/_u", "pkg/a"]),
        (
            r#""pkg/**""#,
            vec!["pkg/_u", "pkg/a", "pkg/a/node", "pkg/target/x"],
        ),
        (
            r#""**""#,
            vec!["pkg", "pkg/_u", "pkg/a", "pkg/a/node", "pkg/target/x"],
        ),
        (r#""./*""#, vec!["pkg"]),
        (r#""./pkg/a/", "pkg/*""#, vec!["pkg/_u", "pkg/a"]),
        (
            "// \"pkg\"\n \"pkg/a\"\n \"pkg/a/node\"",
            vec!["pkg/a", "pkg/a/node"],
        ),
    ] {
        let dir = repo(&[(
            "workspace.blood",
            &format!("Workspace {{ members: [{members}] }}"),
        )]);
        for package_dir in [
            ".",
            "pkg",
            "pkg/a",
            "pkg/a/node",
            "pkg/_u",
            "pkg/target/x",
            "pkg/.hidden",
        ] {
            write(
                dir.path(),
                &format!("{package_dir}/package.blood"),
                &package("p", Some("1.0.0")),
            );
        }
        fs::create_dir_all(dir.path().join("pkg/no-package")).unwrap();

        let expected: Vec<PathBuf> = expected
            .iter()
            .map(|d| Path::new(d).join("package.blood"))
            .collect();
        assert_eq!(release_files(&dir), expected, "{members}");
    }
}

#[test]
fn a_member_the_compiler_refuses_is_an_error() {
    for members in [
        r#""nope""#,
        r#""../outside""#,
        r#""../a""#,
        r#""a/..""#,
        r#""a/../a""#,
        r#""/a""#,
        r#""a*""#,
        r#""*/a""#,
        "a",
    ] {
        let dir = repo(&[
            (
                "workspace.blood",
                &format!("Workspace {{ members: [{members}] }}"),
            ),
            ("a/package.blood", &package("a", Some("1.0.0"))),
        ]);
        assert!(read_version(&dir).is_err(), "{members}");
    }
    let without_members = repo(&[("workspace.blood", "Workspace { }")]);
    let error = read_version(&without_members).unwrap_err();
    assert!(error.contains("workspace.blood"), "{error}");
}

#[cfg(unix)]
#[test]
fn member_patterns_do_not_follow_links_out_of_the_repository() {
    let outside = repo(&[("package.blood", &package("outside", Some("1.0.0")))]);
    let dir = repo(&[
        ("workspace.blood", "Workspace { members: [\"pkg/**\"] }"),
        ("pkg/a/package.blood", &package("a", Some("1.0.0"))),
    ]);
    std::os::unix::fs::symlink(outside.path(), dir.path().join("pkg/link")).unwrap();
    assert_eq!(release_files(&dir), [PathBuf::from("pkg/a/package.blood")]);
}

#[test]
fn package_name_is_the_one_package_a_release_is_known_by() {
    let name = |dir: &TempDir| BloodProject::new().package_name(dir.path()).unwrap();

    assert_eq!(name(&repo(&[("package.blood", QR)])).as_deref(), Some("qr"));

    // The root package names the release, whatever else moves with it.
    let with_root = repo(&[
        ("workspace.blood", "Workspace { members: [\"a\", \".\"] }"),
        ("package.blood", QR),
        ("a/package.blood", &package("a", Some("0.1.0"))),
    ]);
    assert_eq!(name(&with_root).as_deref(), Some("qr"));

    // Two libraries under one tag have no single name.
    assert_eq!(name(&two_libraries("0.1.0")), None);

    let one_versioned = repo(&[
        ("workspace.blood", "Workspace { members: [\"a\", \"b\"] }"),
        ("a/package.blood", &package("a", Some("0.1.0"))),
        ("b/package.blood", &package("b", None)),
    ]);
    assert_eq!(name(&one_versioned).as_deref(), Some("a"));
}

/// Without external packages there is no `package.lock`, so nothing to check and
/// no need for the compiler.
#[test]
fn a_project_without_external_packages_has_no_lock_to_verify() {
    let dir = repo(&[
        ("workspace.blood", "Workspace { members: [\"a\", \"b\"] }"),
        (
            "a/package.blood",
            "Package { name: \"a\", version: \"0.1.0\", deps: [Dep { name: \"b\" }, Dep { name: \"c\", source: .Path { path: \"../c\" } }] } // source: .Git",
        ),
        ("b/package.blood", &package("b", None)),
    ]);
    BloodProject::new().verify_lockfile(dir.path()).unwrap();
}
