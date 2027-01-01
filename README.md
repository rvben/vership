# vership

[![crates.io](https://img.shields.io/crates/v/vership.svg)](https://crates.io/crates/vership)
[![PyPI](https://img.shields.io/pypi/v/vership.svg)](https://pypi.org/project/vership/)
[![CI](https://github.com/rvben/vership/actions/workflows/ci.yml/badge.svg)](https://github.com/rvben/vership/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![codecov](https://codecov.io/gh/rvben/vership/graph/badge.svg)](https://codecov.io/gh/rvben/vership)

A release orchestrator that handles version bumping, changelog generation, and publishing — with zero configuration.

```
$ vership bump patch
✓ Working tree is clean
✓ On branch main
✓ Tag v0.4.1 does not exist
✓ Lock file in sync
✓ Lint passes
✓ Tests pass
→ Bumping 0.4.0 → 0.4.1
→ Updated rust
→ Updating version files
→ Generated changelog (3 entries)
→ Running artifact: cargo run --release -- schema generate
→ Committed: chore: bump version to v0.4.1
→ Tagged: v0.4.1
→ Pushed to origin
```

## Why vership?

Most release tools require config files, plugins, or CI integration before they do anything. vership works out of the box: it detects your project type, runs pre-flight checks, generates a changelog from [conventional commits](https://www.conventionalcommits.org/), bumps the version, and pushes — in one command.

| | vership | cargo-release | semantic-release | git-cliff |
|---|---|---|---|---|
| Zero config | Yes | No | No | No |
| Multi-ecosystem | Rust, Node, Python, Go, Gradle, Ansible, Blood | Rust only | Node only | Any (changelog only) |
| Changelog generation | Built-in | External tool | Plugin | Yes |
| Multi-file version sync | Built-in | No | Plugin | No |
| Artifact regeneration | Built-in | No | Plugin | No |
| Pre-flight checks | Built-in | Partial | No | No |
| Single binary | Yes | Yes | No (Node runtime) | Yes |
| Agent-friendly (`--json`, `schema`) | Yes | No | No | No |


## Install

```bash
# Homebrew
brew install rvben/tap/vership

# From crates.io
cargo install vership

# From PyPI
pip install vership

# From source
git clone https://github.com/rvben/vership && cd vership && cargo install --path .
```

## Quick Start

No setup required. Just use conventional commits and run:

```bash
vership bump patch    # 0.1.0 → 0.1.1
vership bump minor    # 0.1.1 → 0.2.0
vership bump major    # 0.2.0 → 1.0.0
```

Initial release? Tag the version already in your manifest:

```bash
vership release       # tag the current Cargo.toml/package.json version as-is
```

Interrupted run? Continue where it stopped:

```bash
vership resume        # finishes commit/tag/push using the on-disk version
```

Preview before releasing:

```bash
vership bump patch --dry-run
```

## Commands

```
vership bump <patch|minor|major>   Bump version, generate changelog, tag, push
  --dry-run                        Preview without making changes
  --skip-checks                    Skip lint and test checks
  --no-push                        Stop after tagging, do not push
  --prepare                        Commit changes, but do not tag or push
vership release                    Tag the on-disk version as-is (no bump)
  --dry-run / --skip-checks / --no-push / --prepare    same as bump
vership resume                     Finish an interrupted bump (trusts on-disk version)
  --dry-run / --skip-checks / --no-push / --prepare    same as bump
vership changelog [patch|minor|major]  Preview the exact release section
vership preflight [patch|minor|major]  Check the intended release target
vership status                     Show version, project type, unreleased commits
vership verify [<version>]         Verify a release is live on all publish targets
  --targets <list> / --skip <list>         Check only, or leave out, some of the project's targets
vership update-local [<version>]   Update this machine's installs to a version
  --managers <list> / --skip <list>        Filter package managers
  --dry-run                        Print the install commands without running them
vership config init                Create vership.toml with defaults
vership schema                     JSON schema for agent integration
vership completions <shell>        Generate shell completions
```

`bump` auto-detects an interrupted prior run when the on-disk version already
matches the expected post-bump value AND the working tree is dirty. The
explicit `resume` subcommand is the escape hatch for cases where auto-detection
doesn't fire.

## What It Does

`vership bump patch` runs this flow:

1. **Detect** project type (Rust, Rust+Maturin, Node, Go, Python, Gradle, Ansible Collection, Blood)
2. **Check** clean working tree (including untracked files), correct branch, intended tag doesn't exist locally or on origin, lockfile in sync
3. **Check** lint and tests pass (skippable with `--skip-checks`)
4. **Bump** version in project files (Cargo.toml, package.json, pyproject.toml, gradle.properties, galaxy.yml, package.blood) or tag directly (Go)
5. **Update** version references in extra files (`version_files`)
6. **Generate** changelog from conventional commits since last tag
7. **Regenerate** artifacts from commands (`artifacts`)
8. **Commit**, **tag**, and atomically **push** the branch and tag

A repo carrying several manifests is resolved by precedence: `galaxy.yml`, `package.blood` with a version, `Cargo.toml`, `package.json`, `go.mod`, `pyproject.toml`, Gradle. A `package.json` marked `"private": true` is skipped in that order and considered only once nothing else matches, so a vendored test harness or docs site does not outrank the manifest the repo actually releases. The same goes for Blood packages without a version. Set `[project] type` in vership.toml to override detection entirely.

In a [Blood](https://blood-lang.org) workspace, every member with a `version` is released under the same tag, so they must all have the same version. Members without one, such as tests and examples, are left alone. A member with a `vership.toml` of its own is released separately: register it under `[projects]` (see [Independent projects](#independent-projects-in-one-repository)). The checks run `blood check`, `blood lint` and `blood test` for the whole workspace, and `blood pkg fetch` when a package has external dependencies, so `blood` must be on `PATH`. The compiler refuses to test a project that has no tests: set `[checks] tests = false` there. Others add a Blood package by its Git tag, so `vership verify` checks only the tag. Set `[verify] targets` for a program that publishes more, such as a GitHub release.

Your existing CI release workflow (GitHub Actions, etc.) triggers on the tag push as usual. vership handles the local side only.

Release commits carry a `Vership-Release` trailer. If a pre-push hook or the
network fails after the local tag is created but before origin receives it,
rerunning the same command safely removes that unpublished tag and retries the
same version. Vership never rewrites a tag that already exists on origin.

## Post-Release Verification

A pushed tag does not mean the release published: a CI job can fail after tagging, skip a registry, or upload an empty release. `vership verify` checks that a version is actually live everywhere the repo publishes:

```
$ vership verify
verify 0.5.6
  ok   tag        v0.5.6
  ok   release    0.5.6
  ok   crates     0.5.6
  FAIL pypi       not found
```

Targets are autodetected: `tag` and `release` from the GitHub remote, `crates` from Cargo.toml (unless `publish = false`), `pypi` from pyproject.toml, `npm` from a non-private package.json, `homebrew` and `ghcr` from publish steps in `.github/workflows/`. When a workflow names a PyPI publish step (`pypa/gh-action-pypi-publish`, `twine upload` or `uv publish`), a pyproject.toml up to three levels below the root (such as `packaging/python`) adds its distribution too: always when its version comes from the build (`dynamic` or absent), and when it is pinned only if the pin equals the release version and the manifest builds a package (a `[build-system]` table or a `setup.py` beside it). A `uv init` sample app pinned at `0.1.0` builds nothing and is never claimed. A manifest is read only for the targets a run checks, so `--targets`, `--skip` and `verify.skip` keep a malformed file of another ecosystem from failing the run. Naming a target in `--targets` that the project does not have is an error (exit 2), so a run passes only when everything it was asked for was checked. The `[verify]` section in vership.toml can skip targets or set the tap, formula, and image coordinates:

```toml
[verify]
skip = ["npm"]
tap = "owner/homebrew-tap"     # default: <owner>/homebrew-tap
formula = "name"               # default: crate name, else repo name
image = "owner/name"           # default: owner/repo lowercased
```

Blood packages and Ansible collections are installed from their git tag, so the tag is the whole release: `tag` is the only target detected for them, and vership does not expect a GitHub release. A project that publishes more can declare its full list, which replaces detection. A declared `release` needs at least one asset, so a release page with only notes fails:

```toml
[verify]
targets = ["tag", "release"]
```

Homebrew verification reads the formula's stable package version from static `version`, source URL, or Git tag declarations. Dependency versions and comments are ignored; conflicting platform versions or unsupported dynamic declarations produce an error. Formulas with ambiguous download names can declare an explicit `version`.

Exit codes: 0 when every target passes; 8 (`unpublished`, retryable) when anything is missing, version-mismatched, or its check failed transiently. Publishing may still be in flight, so 8 is a state, not a failure. A target that refuses access (HTTP 401 or 403) exits 1 instead, because waiting cannot change it: a private ghcr package needs `GH_TOKEN` (or `GITHUB_TOKEN`, or an inline `docker login` credential) that can read packages, or `--skip ghcr`. To block until a release is fully live, compose with [tarry](https://github.com/rvben/tarry):

```sh
tarry cmd --timeout 20m -- vership verify
```

## Local Install Update

Releasing a tool you use yourself leaves your own machine on the old version, and often on several old versions at once: the same executable can be installed by cargo, uv, npm and Homebrew, and whichever directory comes first on `$PATH` is the one you actually run. `vership update-local` closes that gap:

```
$ vership update-local
update-local 0.5.13
  ok   cargo      0.5.12 -> 0.5.13
  ok   uv         0.5.13
  ok   vership    /Users/you/.cargo/bin/vership (cargo 0.5.13)
                  shadowed /usr/local/bin/vership (unmanaged)
```

Only managers that already hold the package are touched; nothing is newly installed. The package name each manager is asked about comes from the same detection `verify` uses: the crate name from Cargo.toml, every PyPI distribution the release publishes (the root pyproject.toml's, plus those packaged below it, such as `packaging/python`, that `verify` checks for this version), the package name from package.json, the formula from the detected tap.

Before anything is installed, each manager's registry is checked for the target version. This matters because an unpinned reinstall is a silent downgrade: `cargo install <crate> --force` fetches whatever the registry currently serves and exits 0, so running it a minute after `vership bump` would reinstall the version you just replaced. A registry that has not caught up reports `unpublished` (exit 8, retryable) and runs nothing, for every manager and not only the lagging one: registries publish at different speeds on the same release, and a half-updated machine is not a state "retry and you are done" can describe. Exit 8 therefore means the machine is exactly as it was. `--dry-run` reports the same wait and the same exit 8, because a preview that claimed the installs would run would be predicting something a real run at that moment would not do; the commands are still printed. It composes with [tarry](https://github.com/rvben/tarry) to close a release in one line:

```sh
vership bump patch && tarry cmd --timeout 20m -- vership update-local
```

After the installs, every copy of every executable on `$PATH` is reported in `$PATH` order. Ownership is decided by resolved file identity, not by directory, so a hand-copied binary sitting next to a uv shim is reported as unmanaged rather than credited to uv, and its version is left blank rather than guessed. A copy is cargo's when an install root it lives in or is linked through records that package, version, source and executable in its `.crates.toml`, so an install root set anywhere in cargo's configuration is followed without vership resolving that configuration, and a copy built from another source is not credited to the install being updated. A copy resolving into a Homebrew keg is the one exception, credited to brew at the version the keg path states, since Homebrew owns everything under `Cellar/` by construction. That covers the copies no manager was asked about: brew is probed only when the project's tap is detected. A [mise](https://mise.jdx.dev) shim is followed to the executable it hands off to: mise keeps a shim for every name it has ever installed ahead of everything else on `$PATH`, and a shim for a tool mise no longer manages runs the next copy down, so the report shows `shims/vership -> .cargo/bin/vership (cargo 0.5.22)` rather than an unmanaged file. Exit 1 when an install fails, or when a stale or unmanaged copy shadows the one that was updated: an update nothing reaches is not an update.

Installs that would not reproduce the release are reported and left alone: a git or alternate-registry install, and a `cargo install --path` install of a different project. A `--path` install of the project you are in is rebuilt from it. One that already reports the release's version is reported as skipped, with the advice to check out the release's tag with no local changes and the command that rebuilds it with cargo's defaults: the checkout carries that version before the release is cut, so neither the number nor the checkout tells which source the install was built from, and how it was built (features, profile, target, install root) is for cargo's configuration to resolve, not for a guess. Its copy on `$PATH` is likewise marked `warn` and `source unverified` rather than `ok`, since the matching version confirms nothing, and so is a copy this run rebuilt from the checkout, which reaches the release's version from whatever the checkout holds. A warning does not fail the run.

Caveat: the uv update is a pinned `uv tool install <pkg>==<version> --reinstall --refresh`, which is the only deterministic form (`uv tool upgrade` has no `--refresh` and reports nothing to do against a cached index). A pinned reinstall drops `--with` extras the tool was originally installed with; re-add them by hand if you use them.

## Changelog Format

Generated from [conventional commits](https://www.conventionalcommits.org/) in [Keep a Changelog](https://keepachangelog.com/) format:

```markdown
## [0.2.1](https://github.com/you/repo/compare/v0.2.0...v0.2.1) - 2026-03-28

### Added

- **api**: add user endpoint ([abc1234](https://github.com/you/repo/commit/abc1234))

### Fixed

- correct null handling in parser ([def5678](https://github.com/you/repo/commit/def5678))
```

| Commit type | Section |
|-------------|---------|
| `feat` | Added |
| `fix` | Fixed |
| `perf` | Performance |
| `change` | Changed |
| `feat!` / `BREAKING CHANGE` | Breaking Changes |
| `chore`, `docs`, `ci`, `test`, `refactor`, `build`, `style` | Excluded |

### Curated Unreleased notes

Vership promotes hand-written notes under either `## [Unreleased]` (the
canonical Keep a Changelog form) or `## Unreleased`. A fresh canonical
`## [Unreleased]` heading is left behind for the next release. Duplicate or
malformed Unreleased headings stop the release rather than risking incomplete
notes.

When the Unreleased section contains curated content, the release keeps those
notes and merges in the generated entries they do not cover. A generated entry
joins the end of the curated section of the same name (`### Fixed` under
`### Fixed`), sections the notes lack are appended in the generated order, and
an entry is left out when the notes already cover it, so a hand-written
description stands in for the generated line. A note covers a commit in either
of two ways: the commit itself added the note under `## [Unreleased]` (the
usual case, a change that ships with its own release note), or the note cites
the commit's hash (`fixed the parser (abc1234)`, for a note written in a later
commit). Vership lists every merged, noted and cited entry on stderr, and both
`vership changelog <level>` and `vership bump <level> --dry-run` show the exact
section that would be released.

Set `changelog.curated = "replace"` in `vership.toml` to make the curated
notes the whole release instead; every generated entry is then dropped and
listed. Version link-reference definitions at the bottom of the file
(`[1.2.0]: https://...`) are removed during promotion, and every heading or
reference that used one is rewritten to an inline link first.

### Contributor credit

Set `changelog.contributors = true` in `vership.toml` to name outside
contributors in the generated entries:

```markdown
- **api**: add user endpoint by [@octocat](https://github.com/octocat) ([abc1234](https://github.com/you/repo/commit/abc1234))
```

Commit authors and `Co-authored-by` trailers count. The person preparing the
release (matching git's `user.name` or `user.email`), the repository owner, bots
and coding assistants are skipped.

The login is read from the commit's GitHub noreply address, without a network
request. For a contributor who commits with another address, and for one the
release section does not name anywhere (a curated note can replace the credited
entry), vership prints a warning with the commit so you can add the credit by
hand. It never prints an email address.

## Version Files

Projects often have version strings scattered across READMEs, docs, and companion packages. vership updates them all during the bump:

```toml
# Text mode: search/replace with placeholders
[[version_files]]
glob = "README.md"
search = "rev: v{prev}"       # {prev} = old version
replace = "rev: v{version}"   # {version} = new version

# Field mode: update JSON fields directly
[[version_files]]
glob = "npm/*/package.json"
field = "version"

# Wildcard: update all values in an object
[[version_files]]
glob = "package.json"
field = "optionalDependencies.*"
```

All matched files are staged and included in the release commit automatically.

## Artifacts

Some projects need to regenerate files from the built binary during release (schemas, rule exports, API docs). vership runs these commands and commits the output:

```toml
# Capture stdout to a file
[[artifacts]]
command = "cargo run --release -- schema generate-json"
output = "schema.json"

# Or let the command write its own files
[[artifacts]]
command = "make generate-docs"
files = ["docs/api.json"]
```

Commands run from the project root via `sh -c`. Output files are staged automatically. If a declared file doesn't exist after the command runs, the release aborts with a clear error.

## Configuration

**vership works without any configuration.** Only create `vership.toml` if you need to override defaults:

```toml
[project]
branch = "main"              # Branch to release from
type = "go"                  # Skip detection: rust, rust-maturin, node, go,
                             # python, gradle, ansible-collection, blood
tag_prefix = "v"             # Release tags are <tag_prefix><version>; "" tags
                             # the bare version (1.2.3)

[hooks]
pre-bump = "make verify"     # Run before version bump
post-push = "echo done"      # Run after push (e.g. trigger Homebrew update)

[checks]
lint = true                  # Run lint checks (default: true)
tests = true                 # Run tests (default: true)
allow_untracked = false      # Require untracked files to be added or ignored
lint_command = "npm run lint" # Override default lint command
test_command = "npm test"     # Override default test command

[changelog]
unconventional = "exclude"   # "exclude", "include", or "strict"
curated = "merge"            # "merge" generated entries into curated Unreleased
                             # notes, or "replace" them with the notes
contributors = false         # Credit outside contributors in generated entries
```

`tag_prefix` names the tags vership creates and the ones it reads: only tags of the form `<tag_prefix><version>` count as releases of the project. `bump`, `release`, `status` and `changelog` work from them, and `verify` looks for the tag and the GitHub release under that name. Set it to `""` for a repository whose releases are tagged `1.2.3`, as Obsidian plugins must be.

Changing it on a repository that already has releases starts a new tag namespace. To keep the changelog range and the version check anchored to the latest release, give that release a tag under the new name and publish it before the next bump: `git tag 1.2.3 'v1.2.3^{}'`, then `git push origin refs/tags/1.2.3`. vership pushes only the tag it creates, and pushing the alias runs any workflow that triggers on such tags.

## Independent projects in one repository

Register each independently versioned package in the repository's root
`vership.toml`. The existing root project keeps its own tags (`v<version>` unless
`[project] tag_prefix` says otherwise) and commands. A registered project's prefix
is set here, in the registry, never in the project's own `vership.toml`.

```toml
[projects.agent]
path = "packaging/python-agent"
tag_prefix = "shinyhub-agent-v"
# Optional literal repository-relative files/directories used for commit history.
# Default: the package directory. Shared paths may appear in several projects.
paths = ["packaging/python-agent", "examples/agent", ".github/workflows/publish-agent.yml"]
```

Give the package its own `packaging/python-agent/vership.toml`:

```toml
[project]
type = "python"

[checks]
lint_command = "uv run ruff check ."
test_command = "uv run pytest"

[verify]
targets = ["tag", "pypi"]
```

Select the project explicitly, from anywhere inside the repository:

```sh
vership --project agent status
vership --project agent changelog minor
vership --project agent bump minor --dry-run
vership --project agent bump minor --prepare
# Review the release commit, then authorize publication:
vership --project agent release
vership --project agent verify
vership --project agent update-local --dry-run
```

The repository branch and clean-index checks apply to the entire worktree.
Manifests, checks, hooks, version-file globs, artifact paths, and `CHANGELOG.md`
are relative to the selected package directory. Named projects inherit the root
release branch; an explicit conflicting branch is an error. Calling a project
command inside a registered package without `--project` is an error.

A package's history includes commits that touch any of its `paths`. Root history
excludes commits touching only registered package directories. Mixed commits and
explicit shared paths can appear in both changelogs. Compare links use the full
project tags, and tags are sorted by semantic version within each namespace.
Unmerged higher tags block releases until the history is reconciled.

Named projects must declare `verify.targets`: workflow inference is disabled for
them. Supported targets are `tag`, `release`, `crates`, `pypi`, `npm`, `homebrew`,
and `ghcr`. Registry names come from the selected manifest. Homebrew requires
`verify.tap` and `verify.formula`; GHCR requires `verify.image`. `--targets`
narrows this contract and rejects undeclared targets. Root verification and local
install discovery exclude registered independent packages, even at equal versions.

Preparation records the reviewed commit in a local `refs/vership/prepared/` ref
that is never pushed. If HEAD moves afterward,
`release` refuses to tag it. Review the new content and run `release --prepare`
to refresh preparation for the **same version**, then `release`. Refresh updates
the prepared section for intervening project commits and preserves its curated
notes. When the notes do not change, refresh updates only the local preparation
ref, without creating a commit. An amended or rebased preparation also requires explicit refresh. Prepare
one project at a time: a release refuses to push another project's unfinished
release commit. Refreshing and
retrying an unpublished local tag do not replay bump hooks or artifacts.
Interrupted runs may resume only declared release files; foreign staged or dirty
files are preserved and cause an error. Hook-created undeclared changes also
stop the release before committing or pushing. An interruption before the release
commit can replay bump hooks and artifact commands on `resume`; those commands
must tolerate retries.

Project directories must exist, remain within the repository, and cannot be
nested or duplicated. File paths must stay within their selected project.
Independent packages must own their workspace and lockfile; inherited Cargo,
Node, pnpm, or uv workspace locks are unsupported. Batch releases and dependency version
propagation between independent projects are not supported. Existing repositories
without a registry retain their working-directory selection behavior.

## Agent Integration

vership is designed to work with AI coding assistants:

```bash
# Machine-readable project status
vership status --json

# Full command schema for tool discovery
vership schema
```

## License

MIT

## Releasing

Vership owns versioning, changelog generation, release commits, and tags. See
[the release runbook](docs/releases.md) for the verified workflow and recovery policy.
