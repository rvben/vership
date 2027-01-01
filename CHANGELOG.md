# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/).

## [Unreleased]

## [0.5.39](https://github.com/rvben/vership/compare/v0.5.38...v0.5.39) - 2027-01-01

### Fixed

- **verify**: reject a requested target the project does not have ([90270fa](https://github.com/rvben/vership/commit/90270faac0c86bf963a9ca2dc390dffbbc70c628))
- handle closed pipes for schema, capabilities and completions ([65dfed0](https://github.com/rvben/vership/commit/65dfed08ba0fa5c787a1e6ef0e24b75c1502df16))

## [0.5.38](https://github.com/rvben/vership/compare/v0.5.37...v0.5.38) - 2026-12-25

### Added

- **project**: add a Blood project type ([d1e4b02](https://github.com/rvben/vership/commit/d1e4b02c01348818a8a2b0848aa8c546bbf04fb8))

### Fixed

- **release**: stop before writing when a check leaves changes behind ([06df225](https://github.com/rvben/vership/commit/06df2252470776f6098e5f0cfaacc9d513dae828))

## [0.5.37](https://github.com/rvben/vership/compare/v0.5.36...v0.5.37) - 2026-12-22

### Added

- **changelog**: credit outside contributors in generated entries ([86f8a8e](https://github.com/rvben/vership/commit/86f8a8e9e0ea581a5c4c09eb3323aa9fd3b029de))

## [0.5.36](https://github.com/rvben/vership/compare/v0.5.35...v0.5.36) - 2026-12-09

### Fixed

- **update-local**: attribute cargo executables by cargo's own install record ([63eae30](https://github.com/rvben/vership/commit/63eae30c7e491fee3f61f3448787b1bc7a75da20))
- **update-local**: report a path install of this project at the release's version instead of calling it current ([0d033e7](https://github.com/rvben/vership/commit/0d033e750342655fb505b4c74b72e5c4365b08f3))

## [0.5.35](https://github.com/rvben/vership/compare/v0.5.34...v0.5.35) - 2026-12-09

### Fixed

- **verify**: report a registry that refuses access as unverifiable, not missing ([60289b9](https://github.com/rvben/vership/commit/60289b9747d934633011f1802c3a120d394d024e))
- **release**: avoid empty preparation refresh commits ([7d3662d](https://github.com/rvben/vership/commit/7d3662dca8e5e5d56d5dbbc5b188d9b4944ecd0a))

## [0.5.34](https://github.com/rvben/vership/compare/v0.5.33...v0.5.34) - 2026-12-02

### Fixed

- **verify**: claim only built packages and read only wanted manifests ([1b6b94e](https://github.com/rvben/vership/commit/1b6b94ed3316edcbc676e6fccce02c98bfd3bbba))

## [0.5.33](https://github.com/rvben/vership/compare/v0.5.32...v0.5.33) - 2026-12-02

### Fixed

- **update-local**: keep packaged PyPI distributions current ([78c9468](https://github.com/rvben/vership/commit/78c94680117c3bf7eac12a390325b5468e80b593))

## [0.5.32](https://github.com/rvben/vership/compare/v0.5.31...v0.5.32) - 2026-11-19

### Added

- **config**: let the root project choose its release tag prefix ([b5e879c](https://github.com/rvben/vership/commit/b5e879c01e624177e6c2156fd641d578ae628511))

## [0.5.31](https://github.com/rvben/vership/compare/v0.5.30...v0.5.31) - 2026-11-12

### Fixed

- **verify**: only count packaging manifests git tracks as PyPI targets ([8f1c8ee](https://github.com/rvben/vership/commit/8f1c8ee38bba91f32c18f20af9764c43e457a314))

## [0.5.30](https://github.com/rvben/vership/compare/v0.5.29...v0.5.30) - 2026-10-26

### Fixed

- **homebrew**: verify the stable package version ([d920d8a](https://github.com/rvben/vership/commit/d920d8ab7f62e702ac6b5dda6c46e36ddbc017a1))

## [0.5.29](https://github.com/rvben/vership/compare/v0.5.28...v0.5.29) - 2026-10-17

### Fixed

- **http**: use generic verification request identification ([4c5ed61](https://github.com/rvben/vership/commit/4c5ed612e5d974fac367603df058b5f111209672))

## [0.5.28](https://github.com/rvben/vership/compare/v0.5.27...v0.5.28) - 2026-10-17

### Performance

- **verify**: check publication targets concurrently ([350f753](https://github.com/rvben/vership/commit/350f753cf8cb02c98843a42d35219ca449a756e0))

## [0.5.27](https://github.com/rvben/vership/compare/v0.5.26...v0.5.27) - 2026-10-16

### Added

- Explicit independent projects with `--project`, per-package configuration,
  tag namespaces, scoped changelogs, verification targets and local install identity.
- Preparation is bound to a local commit ref. Explicit refresh preserves curated
  notes and includes project commits added after preparation without replaying bump hooks.

### Fixed

- Refuse foreign release changes, cross-project path aliases, inherited workspace
  locks and pushes that would include another project's unfinished preparation.
- Recover interrupted secondary version files and tag-versioned Go releases;
  update only `[project].version` in Python TOML, including single-quoted versions.

- **ci**: validate dependency updates with jactionlint ([26c2ae1](https://github.com/rvben/vership/commit/26c2ae1e93ee9fb0e382a8d75f2faef151d893a3))
- **ci**: read release checksums directly with awk ([ea4a6ea](https://github.com/rvben/vership/commit/ea4a6ea9d5f1133a82aec6ced2e58cf340ef794c))

### Changed

- Releases require reachable namespace tags and greater semantic precedence.
  After HEAD moves (including amend/rebase), run `release --prepare` before release.
- Repository override environment variables (`GIT_DIR`, `GIT_WORK_TREE`, alternate
  indexes/object directories) are rejected. Hook changes must stay within declared
  release files. The root registry is validated when selecting a subdirectory.

## [0.5.26](https://github.com/rvben/vership/compare/v0.5.25...v0.5.26) - 2026-09-28

### Fixed

- **deps**: bump httpmock to 0.8 to drop unmaintained async-std ([345c8c2](https://github.com/rvben/vership/commit/345c8c213db7dfaf3529810add55b05fdb1bef29))
- **bump**: do not rewrite path deps of independently versioned members ([87040f3](https://github.com/rvben/vership/commit/87040f38a07d47b2e612fe83a8909f13e5b86e33))

## [0.5.25](https://github.com/rvben/vership/compare/v0.5.24...v0.5.25) - 2026-09-27

### Fixed

- **deps**: update rustls to 0.23.45 for RUSTSEC-2026-0285 ([a4ce572](https://github.com/rvben/vership/commit/a4ce57273ed7b98724bc1ae1ff76fba3146e6308))

## [0.5.24](https://github.com/rvben/vership/compare/v0.5.23...v0.5.24) - 2026-09-11

### Fixed

- **changelog**: a commit that adds its own note under `## [Unreleased]` no longer has its generated entry listed a second time. Coverage used to be judged only by a cited commit hash, which a commit cannot know for itself, so every change that shipped with its release note appeared twice in the promoted section. Such entries are now reported as `noted` next to the merged and cited ones

## [0.5.23](https://github.com/rvben/vership/compare/v0.5.22...v0.5.23) - 2026-09-05

### Fixed

- **update-local**: follow a mise shim to the executable it hands off to ([1797ec4](https://github.com/rvben/vership/commit/1797ec464c799eac51c9ea45a87cf4f07ea1254a))

## [0.5.22](https://github.com/rvben/vership/compare/v0.5.21...v0.5.22) - 2026-09-05

### Fixed

- **changelog**: rewrite reference-style version headings and links to inline links before their `[x.y.z]:` definitions are stripped
- **changelog**: merge generated entries into curated Unreleased notes ([fcec838](https://github.com/rvben/vership/commit/fcec838f8872b418c773742062b4b9527dea830d))

## [0.5.21](https://github.com/rvben/vership/compare/v0.5.20...v0.5.21) - 2026-09-01

### Added

- **release**: add `--prepare` to create a reviewable release commit without tagging or pushing
- **release**: let `changelog` and `preflight` target patch, minor, or major releases
- **checks**: add an explicit `checks.allow_untracked` escape hatch for release worktrees

### Fixed

- **changelog**: promote bracketed and unbracketed Unreleased headings and fail closed on ambiguous headings
- **changelog**: make previews use the exact release rendering path and disclose replaced generated entries
- **changelog**: recognize `BREAKING CHANGE` footers and avoid duplicating breaking entries
- **changelog**: preserve hook-authored notes, reject mixed valid/malformed headings, and bound commit-message memory
- **checks**: preserve diagnostics from failed lint, test, and lockfile commands
- **checks**: route child output to stderr so command stdout remains machine-readable
- **ci**: update the dependency updater to handle duplicate package names during lockfile refresh
- **config**: reject malformed configuration and invalid changelog policies instead of silently using defaults
- **release**: publish branch and tag atomically, detect remote conflicts, and recover unpublished local tags
- **release**: distinguish prepared commits explicitly without breaking the 0.5.x public Rust API
- **release**: reject untracked files by default and report the actual branch in push instructions

## [0.5.20](https://github.com/rvben/vership/compare/v0.5.19...v0.5.20) - 2026-08-25

### Fixed

- **detect**: rank a private package.json below other project markers ([9fc08f0](https://github.com/rvben/vership/commit/9fc08f097b0e8cce91dc542e1afb6832cd8bf5f0))
- **package**: complete distribution metadata ([7cbb8e4](https://github.com/rvben/vership/commit/7cbb8e42a8ba4298caf82e6ec91ccb397b90a8b5))
- **release**: separate wheel artifacts ([27dde25](https://github.com/rvben/vership/commit/27dde259be5ed64fe213ae21a7633c04bea1daa1))
- **release**: isolate matrix build output ([cde1b0c](https://github.com/rvben/vership/commit/cde1b0c130510673ec36d0b855ecd45846fca426))
- **ci**: install pinned Rust components ([96a87a6](https://github.com/rvben/vership/commit/96a87a6f084dede35e7b455e470efaad271b041c))

## [0.5.18](https://github.com/rvben/vership/compare/v0.5.17...v0.5.18) - 2026-08-13

### Fixed

- **verify**: detect PyPI from what the release publishes ([a0feeac](https://github.com/rvben/vership/commit/a0feeacc4db63489896f16e0f47a28b2fb7657b2))

## [0.5.17](https://github.com/rvben/vership/compare/v0.5.16...v0.5.17) - 2026-08-06

### Fixed

- **update-local**: judge a shadow no outstanding install can reach ([5ce2a04](https://github.com/rvben/vership/commit/5ce2a04b7cc724092863dc2d189fed989e49101a))

## [0.5.16](https://github.com/rvben/vership/compare/v0.5.15...v0.5.16) - 2026-08-06

### Fixed

- **update-local**: stop asserting a version for a copy no manager owns ([bb5b1ab](https://github.com/rvben/vership/commit/bb5b1abecac53353dfeb003a5e5beaf6eb932815))

## [0.5.15](https://github.com/rvben/vership/compare/v0.5.14...v0.5.15) - 2026-08-06

### Fixed

- **update-local**: find workspace installs and scan the project's own binaries ([ec4051f](https://github.com/rvben/vership/commit/ec4051fcccedc9cdb6967d43fce41678863f32d6))

## [0.5.14](https://github.com/rvben/vership/compare/v0.5.13...v0.5.14) - 2026-08-05

### Fixed

- **update-local**: report an unresolvable install as unpublished, not an error ([998d124](https://github.com/rvben/vership/commit/998d12461bb28fa46b7d600abe3ef3f4a72147a5))

## [0.5.13](https://github.com/rvben/vership/compare/v0.5.12...v0.5.13) - 2026-08-01

### Added

- **update-local**: update this machine's installs to a released version ([c6400f8](https://github.com/rvben/vership/commit/c6400f819b60df3eee8b99372404a533066b96b8))

## [0.5.12](https://github.com/rvben/vership/compare/v0.5.11...v0.5.12) - 2026-08-01

### Fixed

- **changelog**: keep exactly one blank line between changelog sections ([bd3a8d7](https://github.com/rvben/vership/commit/bd3a8d7d39d4171422cf9df4ac47b46bcbf11091))

## [0.5.11](https://github.com/rvben/vership/compare/v0.5.10...v0.5.11) - 2026-07-19

### Fixed

- rewrite workspace dep versions for maturin projects too ([b850777](https://github.com/rvben/vership/commit/b850777717e88aa06f0fd1a6fcccc6c0cc357d73))
- honor [workspace].exclude when rewriting workspace dep versions ([9351f01](https://github.com/rvben/vership/commit/9351f019591ac7b2c6da5ba97e0a97b88d38feb2))
- rewrite intra-workspace dependency versions on bump ([bf5f0fb](https://github.com/rvben/vership/commit/bf5f0fb6a18cf71f3b737c4439dedad1b20bb148))

## [0.5.10](https://github.com/rvben/vership/compare/v0.5.9...v0.5.10) - 2026-06-28

### Fixed

- **verify**: resolve Homebrew formula by crate name, not just repo name ([a72c720](https://github.com/rvben/vership/commit/a72c720299d528fe32230efef839bc6c87a42ce0))
- **release**: stage configured version_files when resuming an interrupted bump ([5339e9b](https://github.com/rvben/vership/commit/5339e9b83e205e3a1473697ab6002ae6c9a5ea12))

## [0.5.9](https://github.com/rvben/vership/compare/v0.5.8...v0.5.9) - 2026-06-26

### Added

- **ansible**: detect galaxy.yml and bump the collection version ([866fb11](https://github.com/rvben/vership/commit/866fb11b5889d2b3aa51d5a3829d73a999ff68be))

## [0.5.8](https://github.com/rvben/vership/compare/v0.5.7...v0.5.8) - 2026-06-17

### Added

- **verify**: resolve ghcr credentials for private packages ([c3ae778](https://github.com/rvben/vership/commit/c3ae7787229c37ccd7e08608a632faed1d74befa))

## [0.5.7](https://github.com/rvben/vership/compare/v0.5.6...v0.5.7) - 2026-06-12

### Fixed

- skip empty release commit so resume and retag converge to the tag step ([74d7b47](https://github.com/rvben/vership/commit/74d7b477a930d7f329e42dd71b1318dd6f22468f))

## [0.5.6](https://github.com/rvben/vership/compare/v0.5.5...v0.5.6) - 2026-06-12

### Added

- verify command in clispec schema with unpublished outcome ([bf39ccb](https://github.com/rvben/vership/commit/bf39ccbd55271e52bd7d533c131c829fe2286752))
- vership verify command ([4758d08](https://github.com/rvben/vership/commit/4758d088689864d07f0dd7a31c94174260e83690))
- registry, homebrew, ghcr, release, and remote tag verify checkers ([d975ad4](https://github.com/rvben/vership/commit/d975ad41809a81ec3f45f14cca302f2292efd5b6))
- verify target model and autodetection ([7880d37](https://github.com/rvben/vership/commit/7880d370ed71fd928503652c5728c0c678a89414))
- verify config section and unpublished error kind ([ed3ed4a](https://github.com/rvben/vership/commit/ed3ed4abc441f220b6f71684629d4c03fa62f1dc))

### Fixed

- respect cargo registry restriction lists and exact-match homebrew versions ([a392c5f](https://github.com/rvben/vership/commit/a392c5f2f743a8ec451ffa1d4c23cc98002d135c))

## [0.5.5](https://github.com/rvben/vership/compare/v0.5.4...v0.5.5) - 2026-06-11

### Fixed

- clean help/version stderr and apply --fields after computed status fields ([c299300](https://github.com/rvben/vership/commit/c299300c18efdafc98c7729ce52b4988852f918d))

## [0.5.4](https://github.com/rvben/vership/compare/v0.5.3...v0.5.4) - 2026-06-11

### Added

- **errors**: add Conflict error kind for tag-already-exists pre-flight ([e849dd1](https://github.com/rvben/vership/commit/e849dd12c3b5b66297f28b1a0ded52929b2c0326))
- clispec v0.2 compliance (score 28% -> 100%) ([fdad407](https://github.com/rvben/vership/commit/fdad4078aa318ec7c595a5414970a390b2ebcd05))

### Fixed

- revert require_yes gate and remove dead error kinds ([645676f](https://github.com/rvben/vership/commit/645676f9d0a937d540246fe97915b276a962f90a))

## [0.5.3](https://github.com/rvben/vership/compare/v0.5.2...v0.5.3) - 2026-06-09

### Fixed

- **version**: support pure-workspace Cargo.toml roots ([41b21c5](https://github.com/rvben/vership/commit/41b21c57319aab7235d91398e4f393c97aef788f))

## [0.5.2](https://github.com/rvben/vership/compare/v0.5.1...v0.5.2) - 2026-05-23

### Added

- **changelog**: strip stale version link-ref definitions on promotion ([3152810](https://github.com/rvben/vership/commit/31528104ed1d0dd5ba5ef77786041328e11ab0f6))

### Fixed

- **changelog**: strip semver refs with prerelease and build metadata ([bc9e9f4](https://github.com/rvben/vership/commit/bc9e9f4278dcdb772651f2b79af27d8e4170c72b))
- **changelog**: only strip MAJOR.MINOR-shaped version link-refs ([e888ea9](https://github.com/rvben/vership/commit/e888ea9ce0c50f2fbf35c2835e1b6438cafd9646))

## [0.5.1](https://github.com/rvben/vership/compare/v0.5.0...v0.5.1) - 2026-05-22

### Added

- **changelog**: report [Unreleased] promotion in release status ([f7a3004](https://github.com/rvben/vership/commit/f7a3004f9d8449059a4018c17a41890a5aefc469))
- **changelog**: promote [Unreleased] section on release ([f001587](https://github.com/rvben/vership/commit/f00158722939bc2f48770ef4d68ad3f1ae125ddf))
- **project**: add Gradle / JetBrains plugin project type ([7b855b0](https://github.com/rvben/vership/commit/7b855b076adc0150ebcbe8efc551bc29ef10ad5e))

## [0.5.0](https://github.com/rvben/vership/compare/v0.4.5...v0.5.0) - 2026-04-21

### Breaking Changes

- **release**: unify bump/resume/release behind a shared plan + executor ([a7ab45b](https://github.com/rvben/vership/commit/a7ab45bfac445a67a00a09d1f993a3b278d22526))

## [0.4.5](https://github.com/rvben/vership/compare/v0.4.4...v0.4.5) - 2026-04-13

### Added

- **release**: add --resume flag to force-resume interrupted bump ([585f8f9](https://github.com/rvben/vership/commit/585f8f9dc1ed80e4b0ae03b41de63597f616fb78))

## [0.4.4](https://github.com/rvben/vership/compare/v0.4.3...v0.4.4) - 2026-04-13

### Added

- **release**: auto-resume interrupted bump runs ([fde216b](https://github.com/rvben/vership/commit/fde216b54eac1ccbd01cf9cfce6c9e13ac256901))

## [0.4.3](https://github.com/rvben/vership/compare/v0.4.2...v0.4.3) - 2026-04-03

## [0.4.2](https://github.com/rvben/vership/compare/v0.4.1...v0.4.2) - 2026-04-03

## [0.4.1](https://github.com/rvben/vership/compare/v0.4.0...v0.4.1) - 2026-03-31

### Added

- **config**: add 'config show' subcommand to display resolved configuration ([8eb6f6e](https://github.com/rvben/vership/commit/8eb6f6e6816668f8c43fb74fdb19640c183e28cc))

## [0.4.0](https://github.com/rvben/vership/compare/v0.3.1...v0.4.0) - 2026-03-28

### Added

- **release**: integrate version_files and artifacts into bump flow ([3123251](https://github.com/rvben/vership/commit/31232515bf5a81cea417bf3da9371de19449a545))
- **artifacts**: implement artifact command execution with stdout capture ([649d773](https://github.com/rvben/vership/commit/649d77397d0140bbaba1deeb8b4b8a971ec6b7f7))
- **version_files**: implement JSON field mode with wildcard support ([c6dc46c](https://github.com/rvben/vership/commit/c6dc46ccd96b4316d7d6cd48a73f5ee5ad763ddf))
- **version_files**: implement text mode with glob and placeholder replacement ([23f1041](https://github.com/rvben/vership/commit/23f10418258814d2e8c2201cfd2df6bf49788f68))
- **config**: add version_files and artifacts config structs ([c598530](https://github.com/rvben/vership/commit/c598530b97e5b3e1d43df6298977cdf568323bed))

### Fixed

- preserve JSON key order, validate artifact files exist, add edge case tests ([7930efe](https://github.com/rvben/vership/commit/7930efee6876dade6cea0a04246f69e01d93acd4))

## [0.3.1](https://github.com/rvben/vership/compare/v0.3.0...v0.3.1) - 2026-03-28

### Added

- **detect**: add Go project type detection ([ac3462a](https://github.com/rvben/vership/commit/ac3462a5f206122f47408cc718a307e673c295fb))
- **release**: use 'chore: release' for tag-versioned projects ([4d3aa2d](https://github.com/rvben/vership/commit/4d3aa2d52cfc92179d6b747bde8e7cd1bb34e462))
- **project**: add Go project type with tag-based versioning ([dda34c4](https://github.com/rvben/vership/commit/dda34c4f17ad36ce449a21624137c784c4f89ac3))

## [0.3.0](https://github.com/rvben/vership/compare/v0.2.4...v0.3.0) - 2026-03-28

### Added

- **detect**: add Node and Python project type detection ([70523d0](https://github.com/rvben/vership/commit/70523d000ee3e7b9b67b0592dd68ef81017c14ff))
- **project**: add Node project type with package.json support ([00633a1](https://github.com/rvben/vership/commit/00633a112a8d112b5b4698c36049d347ede2c7d8))
- **project**: add Python project type with pyproject.toml support ([2ed3f83](https://github.com/rvben/vership/commit/2ed3f83b1604dea572eb6860c68cd43541255dac))
- **version**: add package.json and pyproject.toml version parsing ([48fc0db](https://github.com/rvben/vership/commit/48fc0db76b2dd3bbc98726f65283fc3afd30fc0c))

### Fixed

- **node**: use detected package manager for lint and test commands ([027e165](https://github.com/rvben/vership/commit/027e165a616f750c400b0011d9c1cb836bc191c0))

## [0.2.4](https://github.com/rvben/vership/compare/v0.2.3...v0.2.4) - 2026-03-28

### Fixed

- **ci**: download artifacts to /tmp to avoid cargo publish size limit ([2cb9ee9](https://github.com/rvben/vership/commit/2cb9ee9ac0a71774c411a5614a1f02a4ecd86060))

## [0.2.3](https://github.com/rvben/vership/compare/v0.2.2...v0.2.3) - 2026-03-28

### Fixed

- **ci**: use uv publish instead of twine, fix cargo publish --allow-dirty ([54dccff](https://github.com/rvben/vership/commit/54dccff08f6eae3fe425c3afe2d6d0e540019cd0))

## [0.2.2](https://github.com/rvben/vership/compare/v0.2.1...v0.2.2) - 2026-03-28

### Fixed

- **ci**: allow dirty working tree for cargo publish (downloaded artifacts) ([29e9b6c](https://github.com/rvben/vership/commit/29e9b6ced8e6741bec9cd12e830327649a721046))

## [0.2.1](https://github.com/rvben/vership/compare/v0.2.0...v0.2.1) - 2026-03-28

### Fixed

- **ci**: use --zig flag for maturin cross-compilation on GNU targets ([5e65f0b](https://github.com/rvben/vership/commit/5e65f0bc22028467fa77c463c341a85cc853e7b4))

## [0.2.0] - 2026-03-28

### Added

- add --no-push flag to bump command ([9df1baa](https://github.com/rvben/vership/commit/9df1baad4b42307408cdb69a684f4ee28ec3d659))
- **vership**: implement release orchestrator (bump, status, preflight, changelog) ([a782546](https://github.com/rvben/vership/commit/a782546c43f587438ea165005b213e5ba0b8ef3f))
- **vership**: implement config parsing and hook execution ([c325c8c](https://github.com/rvben/vership/commit/c325c8c58853025d76dbfff6d0d10d69d2cfa89e))
- **vership**: implement pre-flight checks (git, lockfile, lint, tests) ([c99e8db](https://github.com/rvben/vership/commit/c99e8db9d728dca548266d8f31dd900d13c5203f))
- **vership**: implement changelog generation from conventional commits ([127fe16](https://github.com/rvben/vership/commit/127fe16c7b675485261fa81a668b3ae70d1328e9))
- **vership**: implement git operations (tags, commits, remote URL, staging) ([12145c3](https://github.com/rvben/vership/commit/12145c3abb64e2bb4bd78f31b1f443cbfa47a175))
- **vership**: implement version parsing, bumping, and project type detection ([32abfbf](https://github.com/rvben/vership/commit/32abfbf4015e8dc3f67767af7afa186a4fe0bb9f))
- **vership**: scaffold project with CLI, error handling, and project type trait ([ad73bfc](https://github.com/rvben/vership/commit/ad73bfcd10418fe00119375cf339976c4078b5ce))

### Fixed

- **vership**: only check tracked files for uncommitted changes ([1dbec7c](https://github.com/rvben/vership/commit/1dbec7cd64a6d9b232d72a39f3dbbab295b5cbec))
- **vership**: address code review findings (TOML parsing, error handling, test coverage) ([a1cbc70](https://github.com/rvben/vership/commit/a1cbc707cf9b0592bb1c331ec93bfe5623bf670f))
