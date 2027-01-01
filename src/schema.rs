use serde_json::{Value, json};

/// Generate a clispec v0.3 schema document.
///
/// The document is hand-authored rather than derived from the clap command tree
/// so it can carry output_fields, mutating markers, and error kinds that clap
/// has no representation for. The `_cmd` parameter is accepted for API
/// compatibility but not used.
pub fn generate(_cmd: &clap::Command) -> Value {
    json!({
        "clispec": "0.3",
        "name": "vership",
        "version": env!("CARGO_PKG_VERSION"),
        "description": "Multi-target release orchestrator",
        "output": {"tty": "text", "piped": "json"},
        "global_args": [
            {
                "name": "--project", "type": "string",
                "description": "Select a named independent project from the repository registry. Required inside registered child directories."
            },
            {
                "name": "--output",
                "type": "string",
                "enum": ["auto", "text", "json"],
                "default": "auto",
                "description": "Output format. auto emits JSON when stdout is not a TTY."
            },
            {
                "name": "-o",
                "type": "string",
                "description": "Alias for --output."
            },
            {
                "name": "--json",
                "type": "boolean",
                "default": false,
                "description": "Alias for --output json (deprecated, prefer --output)."
            }
        ],
        "commands": [
            {
                "name": "bump",
                "description": "Bump version per level, generate changelog, tag, and push. Auto-detects an interrupted prior run and continues it.",
                "effects": "non_idempotent",
                "mutating": true,
                "cardinality": "single",
                "args": [
                    {
                        "name": "level",
                        "type": "string",
                        "required": true,
                        "enum": ["patch", "minor", "major"],
                        "description": "Version bump level"
                    },
                    {
                        "name": "--dry-run",
                        "type": "boolean",
                        "default": false,
                        "description": "Preview changes without modifying anything"
                    },
                    {
                        "name": "--skip-checks",
                        "type": "boolean",
                        "default": false,
                        "description": "Skip lint and test checks"
                    },
                    {
                        "name": "--no-push",
                        "type": "boolean",
                        "default": false,
                        "description": "Stop after tagging, do not push"
                    },
                    {
                        "name": "--prepare",
                        "type": "boolean",
                        "default": false,
                        "conflicts_with": ["--no-push"],
                        "description": "Create the release commit, but do not tag or push"
                    }
                ],
                "output_fields": [
                    {
                        "name": "changed",
                        "type": "boolean",
                        "description": "Whether this invocation made any changes"
                    }
                ]
            },
            {
                "name": "release",
                "description": "Tag and release the on-disk version as-is, without bumping. Use for initial releases or when the version was set manually.",
                "effects": "non_idempotent",
                "mutating": true,
                "cardinality": "single",
                "args": [
                    {
                        "name": "--dry-run",
                        "type": "boolean",
                        "default": false,
                        "description": "Preview changes without modifying anything"
                    },
                    {
                        "name": "--skip-checks",
                        "type": "boolean",
                        "default": false,
                        "description": "Skip lint and test checks"
                    },
                    {
                        "name": "--no-push",
                        "type": "boolean",
                        "default": false,
                        "description": "Stop after tagging, do not push"
                    },
                    {
                        "name": "--prepare",
                        "type": "boolean",
                        "default": false,
                        "conflicts_with": ["--no-push"],
                        "description": "Create the release commit, but do not tag or push"
                    }
                ],
                "output_fields": [
                    {
                        "name": "changed",
                        "type": "boolean",
                        "description": "Whether this invocation made any changes"
                    }
                ]
            },
            {
                "name": "resume",
                "description": "Resume an interrupted bump. Trusts the on-disk version as the target and finishes the commit/tag/push flow.",
                "effects": "non_idempotent",
                "mutating": true,
                "cardinality": "single",
                "args": [
                    {
                        "name": "--dry-run",
                        "type": "boolean",
                        "default": false,
                        "description": "Preview changes without modifying anything"
                    },
                    {
                        "name": "--skip-checks",
                        "type": "boolean",
                        "default": false,
                        "description": "Skip lint and test checks"
                    },
                    {
                        "name": "--no-push",
                        "type": "boolean",
                        "default": false,
                        "description": "Stop after tagging, do not push"
                    },
                    {
                        "name": "--prepare",
                        "type": "boolean",
                        "default": false,
                        "conflicts_with": ["--no-push"],
                        "description": "Create the release commit, but do not tag or push"
                    }
                ],
                "output_fields": [
                    {
                        "name": "changed",
                        "type": "boolean",
                        "description": "Whether this invocation made any changes"
                    }
                ]
            },
            {
                "name": "changelog",
                "description": "Preview changelog for unreleased commits.",
                "effects": "read_only",
                "mutating": false,
                "cardinality": "single",
                "args": [{
                    "name": "level",
                    "type": "string",
                    "required": false,
                    "default": "patch",
                    "enum": ["patch", "minor", "major"],
                    "description": "Version bump level to preview"
                }],
                "stdout_schema": {}
            },
            {
                "name": "preflight",
                "description": "Run all pre-flight checks without releasing.",
                "effects": "read_only",
                "mutating": false,
                "cardinality": "single",
                "args": [{
                    "name": "level",
                    "type": "string",
                    "required": false,
                    "default": "patch",
                    "enum": ["patch", "minor", "major"],
                    "description": "Version bump level whose tag should be checked"
                }],
                "stdout_schema": {}
            },
            {
                "name": "status",
                "description": "Show current version, unreleased commits, and project type.",
                "effects": "read_only",
                "mutating": false,
                "cardinality": "unbounded",
                "pagination": {"style": "offset", "limit_arg": "--limit", "offset_arg": "--offset"},
                "fields_arg": "--fields",
                "args": [
                    {
                        "name": "--limit",
                        "type": "integer",
                        "required": false,
                        "default": 0,
                        "description": "Maximum number of unreleased commits to show (0 = no limit)"
                    },
                    {
                        "name": "--offset",
                        "type": "integer",
                        "required": false,
                        "default": 0,
                        "description": "Offset into the unreleased commit list for pagination"
                    },
                    {
                        "name": "--fields",
                        "type": "string",
                        "required": false,
                        "description": "Comma-separated output fields to include"
                    }
                ],
                "output_fields": [
                    {"name": "selection", "type": "object", "description": "Resolved project, root and tag_prefix when independent projects are registered."},
                    {"name": "project_type", "type": "string"},
                    {
                        "name": "name",
                        "type": "string",
                        "description": "Package identity when meaningful (e.g. an Ansible collection FQCN namespace.name); omitted otherwise"
                    },
                    {"name": "current_version", "type": "string"},
                    {"name": "latest_tag", "type": "string", "description": "Latest release tag; omitted when the project has no tags."},
                    {"name": "unreleased_commits", "type": "integer"},
                    {
                        "name": "commits",
                        "type": "array",
                        "items": {"type": "object"},
                        "description": "Unreleased commits (subject to --limit and --offset)"
                    },
                    {
                        "name": "truncated",
                        "type": "boolean",
                        "description": "Present and true when --limit or --offset bounded the commit list"
                    },
                    {
                        "name": "total_commits",
                        "type": "integer",
                        "description": "Total unreleased commits when truncated is true"
                    }
                ]
            },
            {
                "name": "verify",
                "description": "Verify a released version is live on all publish targets (git tag, GitHub release, crates.io, PyPI, npm, Homebrew tap, ghcr). Exit 0 when all targets pass. Exit 1 when a target refuses access (HTTP 401/403, e.g. a private ghcr package without a token that can read packages), since waiting cannot make it pass. Outcome 'unpublished' (exit 8, retryable) when targets are missing the version or a check failed transiently. Compose with tarry for waiting: tarry cmd -- vership verify.",
                "effects": "read_only",
                "mutating": false,
                "cardinality": "bounded",
                "args": [
                    {
                        "name": "version",
                        "type": "string",
                        "required": false,
                        "description": "Version to verify, with or without leading v (defaults to the on-disk version)"
                    },
                    {
                        "name": "--targets",
                        "type": "string",
                        "required": false,
                        "description": "Comma-separated subset of the project's targets to check: tag, release, crates, pypi, npm, homebrew, ghcr. A target the project does not have is a config error (exit 2), not a pass"
                    },
                    {
                        "name": "--skip",
                        "type": "string",
                        "required": false,
                        "description": "Comma-separated targets to skip"
                    }
                ],
                "output_fields": [
                    {"name": "version", "type": "string", "description": "Version that was verified"},
                    {"name": "ok", "type": "boolean", "description": "True when every target has the version"},
                    {
                        "name": "targets",
                        "type": "array",
                        "items": {"type": "object"},
                        "description": "Per-target results: {name, ok, found, detail, retryable}; retryable is false for a target that refused access"
                    }
                ]
            },
            {
                "name": "update-local",
                "description": "Update this machine's installs of the released package (cargo, uv, npm, Homebrew) to a version, then report which copy $PATH actually reaches. Each manager is checked against the index its own installer resolves against before anything is installed, so a version that is not published yet reports outcome 'unpublished' (exit 8, retryable) instead of silently reinstalling the current version. An install that runs anyway and cannot resolve the version is retried once with the manager's cache bypassed, and still reports 'unpublished' rather than a general error, so a registry that has not finished propagating never looks like a permanent failure. Exit 1 when an install fails for any other reason, or when a stale or unmanaged copy shadows the updated one on $PATH. Compose with tarry to close a release: vership bump patch && tarry cmd -- vership update-local.",
                "effects": "non_idempotent",
                "mutating": true,
                "cardinality": "bounded",
                "args": [
                    {
                        "name": "version",
                        "type": "string",
                        "required": false,
                        "description": "Version to install, with or without leading v (defaults to the on-disk version)"
                    },
                    {
                        "name": "--managers",
                        "type": "string",
                        "required": false,
                        "description": "Comma-separated subset of package managers to update: cargo, uv, npm, brew"
                    },
                    {
                        "name": "--skip",
                        "type": "string",
                        "required": false,
                        "description": "Comma-separated package managers to skip"
                    },
                    {
                        "name": "--dry-run",
                        "type": "boolean",
                        "required": false,
                        "description": "Print the install commands without running them"
                    }
                ],
                "output_fields": [
                    {"name": "version", "type": "string", "description": "Target version"},
                    {"name": "ok", "type": "boolean", "description": "True when every managed install is at the version and $PATH reaches one of them"},
                    {"name": "changed", "type": "boolean", "description": "True when at least one install was updated"},
                    {"name": "dry_run", "type": "boolean", "description": "True when nothing was executed"},
                    {
                        "name": "installs",
                        "type": "array",
                        "items": {"type": "object"},
                        "description": "Per-manager results: {manager, package, before, after, action, detail, commands}; action is one of already-current, updated, planned, pending, skipped, failed"
                    },
                    {
                        "name": "binaries",
                        "type": "array",
                        "items": {"type": "object"},
                        "description": "Per-executable $PATH resolution: {name, path, dispatches_to, manager, version, source_unverified, shadowed}; path is the copy the shell runs, shadowed lists the copies behind it, each with the same fields. dispatches_to is the executable the copy hands off to when it is a mise shim, whose manager and version are then reported; null for a program itself. A null path means the name was looked for and not found, and every field describing a copy, source_unverified included, is then null. A null manager is an unmanaged copy, whose version is deliberately not guessed. source_unverified is true for a copy owned by a path install of this project at the release's version, whether it already reported that version (see that install's skipped entry) or this run rebuilt it from the checkout, as neither confirms the copy holds the release's tag; the text report marks such a winner warn instead of ok, which does not fail the run. The names scanned are the project's own declared binaries as well as any an install provides, so a stale copy is still caught when no manager holds the package."
                    },
                    {
                        "name": "considered",
                        "type": "array",
                        "items": {"type": "object"},
                        "description": "What each manager was asked about: {manager, packages}. Distinguishes the two causes of an empty installs list: an empty considered means this project publishes nothing that manager could hold, a non-empty one means it does and none is installed. A Cargo workspace contributes one entry per member package."
                    }
                ]
            },
            {
                "name": "config init",
                "description": "Create vership.toml with detected defaults.",
                "effects": "non_idempotent",
                "mutating": true,
                "cardinality": "single",
                "args": [],
                "stdout_schema": {}
            },
            {
                "name": "config show",
                "description": "Show resolved effective configuration.",
                "effects": "read_only",
                "mutating": false,
                "cardinality": "single",
                "args": [],
                "stdout_schema": {}
            },
            {
                "name": "capabilities",
                "description": "Describe offline-safe CLI capabilities.",
                "effects": "read_only",
                "mutating": false,
                "cardinality": "single",
                "args": [],
                "example": {"args": ["capabilities"]},
                "output_fields": [
                    {"name": "name", "type": "string"},
                    {"name": "version", "type": "string"},
                    {"name": "clispec", "type": "string"},
                    {"name": "output", "type": "array", "items": {"type": "string"}},
                    {"name": "features", "type": "array", "items": {"type": "string"}}
                ]
            },
            {
                "name": "schema",
                "description": "Print JSON schema for agent integration.",
                "effects": "read_only",
                "mutating": false,
                "cardinality": "single",
                "args": [],
                "stdout_schema": {"$ref": "https://clispec.dev/schema/v0.3.json"}
            },
            {
                "name": "completions",
                "description": "Generate shell completions.",
                "effects": "read_only",
                "mutating": false,
                "output_kind": "opaque",
                "media_type": "text/plain",
                "args": [
                    {
                        "name": "shell",
                        "type": "string",
                        "required": true,
                        "enum": ["bash", "elvish", "fish", "powershell", "zsh"],
                        "description": "Shell to generate completions for"
                    }
                ]
            }
        ],
        "outcomes": [
            {
                "name": "unpublished",
                "code": 8,
                "description": "One or more publish targets are missing the expected version. Publishing may still be in flight; retry or wait with tarry."
            }
        ],
        "errors": [
            {
                "kind": "config",
                "exit_code": 2,
                "retryable": false,
                "description": "Configuration file is missing or malformed."
            },
            {
                "kind": "git",
                "exit_code": 3,
                "retryable": false,
                "description": "Git operation failed."
            },
            {
                "kind": "check_failed",
                "exit_code": 4,
                "retryable": false,
                "description": "A pre-flight check (lint, tests, branch, etc.) failed."
            },
            {
                "kind": "hook_failed",
                "exit_code": 5,
                "retryable": false,
                "description": "A configured hook script exited non-zero."
            },
            {
                "kind": "version",
                "exit_code": 6,
                "retryable": false,
                "description": "Version is invalid, missing, or would not produce a valid bump."
            },
            {
                "kind": "conflict",
                "exit_code": 7,
                "retryable": false,
                "description": "The target tag already exists or the requested state conflicts with immutable repository state. Re-running will not converge."
            },
            {
                "kind": "error",
                "exit_code": 1,
                "retryable": false,
                "description": "General error."
            }
        ]
    })
}
