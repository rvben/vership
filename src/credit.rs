//! Credit for outside contributors in generated changelog entries.
//!
//! A GitHub login is read only from a GitHub noreply address, which states it.
//! Any other author is reported instead of guessed at, and an email address is
//! never part of the output.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

use crate::changelog::{parse_conventional_commit, produces_entry};
use crate::git::Commit;

/// An author or co-author as recorded in a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Person {
    pub name: String,
    pub email: String,
}

impl Person {
    /// Parse the `Name <email>` value of a `Co-authored-by` trailer.
    pub fn parse(value: &str) -> Option<Self> {
        let (name, rest) = value.trim().rsplit_once('<')?;
        let email = rest.strip_suffix('>')?;
        Some(Self {
            name: name.trim().to_string(),
            email: email.trim().to_string(),
        })
    }
}

/// Whose commits need no credit: the person preparing the release and the
/// owner of the repository.
#[derive(Debug, Default)]
pub(crate) struct Maintainer {
    pub name: Option<String>,
    pub email: Option<String>,
    pub owner: Option<String>,
}

/// The owner segment of a normalized `https://host/owner/repo` remote URL.
pub(crate) fn remote_owner(remote_url: &str) -> Option<String> {
    let (_, path) = remote_url.split_once("://")?;
    let owner = path.split('/').nth(1)?;
    (!owner.is_empty()).then(|| owner.to_string())
}

#[derive(Debug, PartialEq, Eq)]
enum Identity {
    Login(String),
    Unknown(String),
    /// The maintainer or an automated author.
    Uncredited,
}

/// GitHub logins of coding assistants that carry no `[bot]` suffix.
const ASSISTANT_LOGINS: [&str; 4] = ["claude", "codex", "copilot", "cursoragent"];

/// Addresses that belong to software. Names are not evidence: people share
/// them with assistants.
fn automated_address(email: &str) -> bool {
    let email = email.to_ascii_lowercase();
    email.starts_with("noreply@")
        || email.starts_with("no-reply@")
        || email == "cursoragent@cursor.com"
}

fn same(left: Option<&str>, right: &str) -> bool {
    left.is_some_and(|left| left.eq_ignore_ascii_case(right))
}

fn identify(person: &Person, maintainer: &Maintainer) -> Identity {
    static NOREPLY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:\d+\+)?([a-z0-9][a-z0-9-]*)(\[bot\])?@users\.noreply\.github\.com$")
            .expect("valid regex")
    });
    let name = person.name.as_str();
    if same(maintainer.email.as_deref(), &person.email)
        || same(maintainer.name.as_deref(), name)
        || name.to_ascii_lowercase().ends_with("[bot]")
        || automated_address(&person.email)
    {
        return Identity::Uncredited;
    }
    match NOREPLY.captures(&person.email) {
        Some(captures) => {
            let login = &captures[1];
            if captures.get(2).is_some()
                || ASSISTANT_LOGINS
                    .iter()
                    .any(|assistant| assistant.eq_ignore_ascii_case(login))
                || same(maintainer.owner.as_deref(), login)
            {
                Identity::Uncredited
            } else {
                Identity::Login(login.to_string())
            }
        }
        // Some clients record the address as the name.
        None if name.contains('@') => Identity::Unknown("the author".to_string()),
        None => Identity::Unknown(name.to_string()),
    }
}

/// Whether `text` names `@login` as a whole handle, unlike `package@login`.
fn mentions(text: &str, login: &str) -> bool {
    let text = text.to_ascii_lowercase();
    let handle = format!("@{}", login.to_ascii_lowercase());
    text.match_indices(&handle).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + handle.len()..].chars().next();
        !before.is_some_and(|c| c.is_alphanumeric() || "-_./".contains(c))
            && !after.is_some_and(|c| c.is_ascii_alphanumeric() || c == '-')
    })
}

fn credit_suffix(logins: &[&str]) -> String {
    let links: Vec<String> = logins
        .iter()
        .map(|login| format!("[@{login}](https://github.com/{login})"))
        .collect();
    match links.as_slice() {
        [] => String::new(),
        [one] => format!(" by {one}"),
        [first @ .., last] => format!(" by {} and {last}", first.join(", ")),
    }
}

/// The contributors behind the commits that produce a changelog entry.
#[derive(Debug, Default)]
pub(crate) struct Credits {
    /// Login and short hash of the commit it was read from.
    known: Vec<(String, String)>,
    /// Name and short hash where the commit does not state a login.
    unknown: Vec<(String, String)>,
}

impl Credits {
    /// What the release section leaves uncredited, one message per finding.
    pub fn warnings(&self, section: &str) -> Vec<String> {
        let unnamed = self
            .known
            .iter()
            .filter(|(login, _)| !mentions(section, login))
            .map(|(login, hash)| {
                format!("Warning: the notes for {hash} do not credit @{login}; add it by hand")
            });
        let unknown = self.unknown.iter().map(|(name, hash)| {
            format!(
                "Warning: no GitHub login found for {name} ({hash}); check that the notes credit them"
            )
        });
        unnamed.chain(unknown).collect()
    }
}

/// Append each outside contributor to the subject of their commit, so every
/// rendering of that commit's entry carries the same credit.
pub(crate) fn apply(
    commits: Vec<Commit>,
    people: &HashMap<String, Vec<Person>>,
    maintainer: &Maintainer,
    unconventional_mode: &str,
) -> (Vec<Commit>, Credits) {
    let mut credits = Credits::default();
    let commits = commits
        .into_iter()
        .map(|mut commit| {
            if !produces_entry(&commit, unconventional_mode) {
                return commit;
            }
            let short = commit.hash[..7.min(commit.hash.len())].to_string();
            let mut logins: Vec<String> = Vec::new();
            for person in people.get(&commit.hash).into_iter().flatten() {
                match identify(person, maintainer) {
                    Identity::Login(login) => {
                        if !logins.iter().any(|seen| seen.eq_ignore_ascii_case(&login)) {
                            logins.push(login);
                        }
                    }
                    Identity::Unknown(name) => {
                        let finding = (name, short.clone());
                        if !credits.unknown.contains(&finding) {
                            credits.unknown.push(finding);
                        }
                    }
                    Identity::Uncredited => {}
                }
            }
            let subject = commit.subject().to_string();
            let missing: Vec<&str> = logins
                .iter()
                .map(String::as_str)
                .filter(|login| !mentions(&subject, login))
                .collect();
            let mut credited = commit.message.clone();
            credited.insert_str(subject.len(), &credit_suffix(&missing));
            // A subject such as `docs:` has no description, and text after it
            // would turn it into a conventional commit of another section.
            if parse_conventional_commit(&credited).is_some()
                == parse_conventional_commit(&commit.message).is_some()
            {
                commit.message = credited;
            }
            credits
                .known
                .extend(logins.into_iter().map(|login| (login, short.clone())));
            commit
        })
        .collect();
    (commits, credits)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(name: &str, email: &str) -> Person {
        Person {
            name: name.into(),
            email: email.into(),
        }
    }

    fn maintainer() -> Maintainer {
        Maintainer {
            name: Some("Max Owner".into()),
            email: Some("max@example.com".into()),
            owner: Some("maxowner".into()),
        }
    }

    fn run(message: &str, people: Vec<Person>, mode: &str) -> (String, Credits) {
        let hash = "abc1234def".to_string();
        let commit = Commit {
            hash: hash.clone(),
            message: message.into(),
        };
        let (commits, credits) = apply(
            vec![commit],
            &HashMap::from([(hash, people)]),
            &maintainer(),
            mode,
        );
        (commits[0].message.clone(), credits)
    }

    #[test]
    fn reads_a_login_from_both_noreply_forms_only() {
        for (email, expected) in [
            (
                "123+ada-l@users.noreply.github.com",
                Identity::Login("ada-l".into()),
            ),
            (
                "Ada@users.noreply.github.com",
                Identity::Login("Ada".into()),
            ),
            ("ada@example.com", Identity::Unknown("Ada".into())),
            ("claude@example.com", Identity::Unknown("Ada".into())),
            (
                "1+ada@users.noreply.github.com.example.com",
                Identity::Unknown("Ada".into()),
            ),
        ] {
            assert_eq!(
                identify(&person("Ada", email), &maintainer()),
                expected,
                "{email}"
            );
        }
    }

    #[test]
    fn skips_the_maintainer_bots_and_assistants() {
        for (name, email) in [
            ("Max Owner", "old-address@example.com"),
            ("Max", "MAX@example.com"),
            ("Max", "7+MaxOwner@users.noreply.github.com"),
            (
                "dependabot[bot]",
                "49699333+dependabot[bot]@users.noreply.github.com",
            ),
            ("helper", "5+helper[bot]@users.noreply.github.com"),
            ("Copilot", "198982749+Copilot@users.noreply.github.com"),
            ("Claude", "noreply@example.com"),
            ("Claude", "8+claude@users.noreply.github.com"),
            ("Cursor Agent", "cursoragent@cursor.com"),
        ] {
            assert_eq!(
                identify(&person(name, email), &maintainer()),
                Identity::Uncredited,
                "{name} {email}"
            );
        }
    }

    #[test]
    fn credits_author_and_co_authors_once_and_keeps_the_breaking_footer() {
        let (message, credits) = run(
            "feat: new api\n\nBREAKING CHANGE: old one is gone",
            vec![
                person("Ada", "1+ada@users.noreply.github.com"),
                person("Bob", "bob@users.noreply.github.com"),
                person("Ada", "Ada@users.noreply.github.com"),
                person("Cy", "3+cy@users.noreply.github.com"),
            ],
            "exclude",
        );
        assert_eq!(
            message,
            "feat: new api by [@ada](https://github.com/ada), [@bob](https://github.com/bob) and [@cy](https://github.com/cy)\n\nBREAKING CHANGE: old one is gone"
        );
        assert!(credits.warnings(&message).is_empty());
    }

    #[test]
    fn a_subject_that_names_the_contributor_is_left_alone() {
        let ada = || vec![person("Ada", "1+ada@users.noreply.github.com")];
        let (named, _) = run("fix: crash (thanks @Ada)", ada(), "exclude");
        assert_eq!(named, "fix: crash (thanks @Ada)");
        let (other, _) = run("fix: crash (thanks @ada-lovelace)", ada(), "exclude");
        assert!(other.ends_with(" by [@ada](https://github.com/ada)"));
        let (package, _) = run("fix: support react@ada", ada(), "exclude");
        assert!(package.ends_with(" by [@ada](https://github.com/ada)"));
    }

    #[test]
    fn a_subject_without_a_description_keeps_its_entry() {
        let (message, credits) = run(
            "docs:",
            vec![person("Ada", "1+ada@users.noreply.github.com")],
            "include",
        );
        assert_eq!(message, "docs:");
        assert_eq!(credits.warnings(&message).len(), 1);
    }

    #[test]
    fn an_address_recorded_as_the_name_is_not_printed() {
        let (_, credits) = run(
            "fix: crash",
            vec![person("bob@example.com", "bob@example.com")],
            "exclude",
        );
        let warnings = credits.warnings("");
        assert_eq!(warnings.len(), 1);
        assert!(!warnings[0].contains("bob"), "{warnings:?}");
    }

    #[test]
    fn only_commits_with_an_entry_are_credited_or_reported() {
        let people = || {
            vec![
                person("Ada", "1+ada@users.noreply.github.com"),
                person("Bob", "bob@example.com"),
            ]
        };
        for (message, mode) in [
            ("chore: tidy", "include"),
            ("tidy up", "exclude"),
            ("Merge branch 'x'", "include"),
        ] {
            let (result, credits) = run(message, people(), mode);
            assert_eq!(result, message);
            assert!(credits.warnings("").is_empty(), "{message}");
        }
        let (result, _) = run("tidy up", people(), "include");
        assert_eq!(result, "tidy up by [@ada](https://github.com/ada)");
    }

    #[test]
    fn warnings_name_the_person_and_commit_but_never_the_address() {
        let (_, credits) = run(
            "fix: crash",
            vec![
                person("Ada", "1+ada@users.noreply.github.com"),
                person("Bob", "bob@example.com"),
            ],
            "exclude",
        );
        let warnings = credits.warnings("- a curated note thanking @adam");
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings[0].contains("abc1234") && warnings[0].contains("@ada;"));
        assert!(warnings[1].contains("Bob (abc1234)"));
        assert!(!warnings.concat().contains("example.com"));
    }

    #[test]
    fn parses_trailers_and_remote_owners() {
        assert_eq!(
            Person::parse("Ada L <ada@example.com>"),
            Some(person("Ada L", "ada@example.com"))
        );
        assert_eq!(Person::parse("Ada L"), None);
        assert_eq!(
            remote_owner("https://github.com/maxowner/tool").as_deref(),
            Some("maxowner")
        );
        assert_eq!(remote_owner("/srv/git/tool"), None);
    }
}
