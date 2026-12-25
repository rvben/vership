//! Reads what a release needs from `package.blood` and `workspace.blood`.
//!
//! A manifest is one value, `Package { ... }` or `Workspace { ... }`, in Blood's
//! own syntax: `name: value` fields separated by commas or line breaks, nested
//! values, strings, and `//` comments (there are no block comments). Only the
//! fields a release needs are read. Judging the rest is the compiler's work.

use std::ops::Range;

use crate::error::{Error, Result};

/// A string, and where its text is in the manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Text {
    /// The text between the quotes as written. Escapes are not decoded: no version
    /// and no member path needs one.
    pub value: String,
    pub span: Range<usize>,
}

#[derive(Debug)]
pub(super) struct Package {
    pub name: Option<String>,
    pub version: Option<Text>,
    /// Whether a dependency comes from outside the workspace, which is what
    /// `package.lock` records.
    pub external: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Word(String),
    Text(Text),
    Mark(char),
}

impl Token {
    fn is(&self, mark: char) -> bool {
        *self == Token::Mark(mark)
    }

    fn word(&self) -> Option<&str> {
        match self {
            Token::Word(word) => Some(word),
            _ => None,
        }
    }
}

/// Read a `package.blood`. `file` names it in errors.
pub(super) fn package(file: &str, content: &str) -> Result<Package> {
    let tokens = body(file, content, "Package")?;
    Ok(Package {
        name: text_field(file, &tokens, "name")?.map(|text| text.value),
        version: text_field(file, &tokens, "version")?,
        external: tokens.windows(4).any(|t| {
            t[0].word() == Some("source")
                && t[1].is(':')
                && t[2].is('.')
                && t[3].word().is_some_and(|kind| kind != "Path")
        }),
    })
}

/// Read the `members` of a `workspace.blood`, as written.
pub(super) fn members(file: &str, content: &str) -> Result<Vec<String>> {
    let tokens = body(file, content, "Workspace")?;
    let malformed = || invalid(file, "`members` must be a list of strings");
    let value = field(file, &tokens, "members")?
        .ok_or_else(|| invalid(file, "Workspace needs a field `members`"))?;
    if !value.first().is_some_and(|t| t.is('[')) {
        return Err(malformed());
    }
    let mut members = Vec::new();
    for token in &value[1..] {
        match token {
            Token::Text(text) => members.push(text.value.clone()),
            Token::Mark(',') => {}
            Token::Mark(']') => return Ok(members),
            _ => return Err(malformed()),
        }
    }
    Err(malformed())
}

fn invalid(file: &str, message: impl std::fmt::Display) -> Error {
    Error::Other(format!("{file}: {message}"))
}

/// The tokens between the braces of `kind { ... }`.
fn body(file: &str, content: &str, kind: &str) -> Result<Vec<Token>> {
    let mut tokens = tokenize(file, content)?;
    if tokens.first().and_then(Token::word) != Some(kind)
        || !tokens.get(1).is_some_and(|t| t.is('{'))
    {
        return Err(invalid(file, format!("expected `{kind} {{`")));
    }
    tokens.drain(..2);
    let mut depth = 0usize;
    for (at, token) in tokens.iter().enumerate() {
        match token {
            Token::Mark('{' | '[' | '(') => depth += 1,
            Token::Mark('}' | ']' | ')') if depth == 0 => {
                tokens.truncate(at);
                return Ok(tokens);
            }
            Token::Mark('}' | ']' | ')') => depth -= 1,
            _ => {}
        }
    }
    Err(invalid(file, format!("`{kind} {{` is not closed")))
}

/// The tokens that follow `name:` directly inside the manifest's braces. A field
/// of a nested value, such as a dependency, does not count.
fn field<'a>(file: &str, tokens: &'a [Token], name: &str) -> Result<Option<&'a [Token]>> {
    let mut depth = 0usize;
    let mut found = None;
    for (at, token) in tokens.iter().enumerate() {
        match token {
            Token::Mark('{' | '[' | '(') => depth += 1,
            Token::Mark('}' | ']' | ')') => depth = depth.saturating_sub(1),
            Token::Word(word)
                if depth == 0 && word == name && tokens.get(at + 1).is_some_and(|t| t.is(':')) =>
            {
                if found.is_some() {
                    return Err(invalid(file, format!("duplicate field `{name}`")));
                }
                found = Some(&tokens[at + 2..]);
            }
            _ => {}
        }
    }
    Ok(found)
}

fn text_field(file: &str, tokens: &[Token], name: &str) -> Result<Option<Text>> {
    match field(file, tokens, name)? {
        None => Ok(None),
        Some([Token::Text(text), ..]) => Ok(Some(text.clone())),
        Some(_) => Err(invalid(file, format!("`{name}` must be a string"))),
    }
}

fn tokenize(file: &str, content: &str) -> Result<Vec<Token>> {
    let bytes = content.as_bytes();
    let mut tokens = Vec::new();
    // A manifest may start with a byte order mark.
    let mut at = content.len() - content.trim_start_matches('\u{feff}').len();
    while let Some(c) = content[at..].chars().next() {
        let rest = &content[at..];
        if rest.starts_with("//") {
            at += rest.find('\n').unwrap_or(rest.len());
        } else if let Some((text, end)) = string(file, content, at)? {
            tokens.push(Token::Text(text));
            at = end;
        } else if c.is_ascii_alphanumeric() || c == '_' {
            let start = at;
            while at < bytes.len() && (bytes[at].is_ascii_alphanumeric() || bytes[at] == b'_') {
                at += 1;
            }
            tokens.push(Token::Word(content[start..at].to_string()));
        } else {
            if !c.is_whitespace() {
                tokens.push(Token::Mark(c));
            }
            at += c.len_utf8();
        }
    }
    Ok(tokens)
}

/// The string that starts at `at`, if one does, and the position after it:
/// `"..."`, raw `r"..."` and `r#"..."#`, or a block between `"""`.
fn string(file: &str, content: &str, at: usize) -> Result<Option<(Text, usize)>> {
    let rest = &content[at..];
    let unclosed = || {
        let line = content[..at].matches('\n').count() + 1;
        invalid(file, format!("line {line}: a string is not closed"))
    };
    let (start, close) = if let Some(raw) = rest.strip_prefix('r') {
        let hashes = raw.len() - raw.trim_start_matches('#').len();
        if !raw[hashes..].starts_with('"') {
            return Ok(None);
        }
        (at + 1 + hashes + 1, format!("\"{}", "#".repeat(hashes)))
    } else if rest.starts_with("\"\"\"") {
        (at + 3, "\"\"\"".to_string())
    } else if rest.starts_with('"') {
        let start = at + 1;
        let mut escaped = false;
        for (offset, c) in content[start..].char_indices() {
            match c {
                '\n' => break,
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => return Ok(Some(text(content, start, start + offset, 1))),
                _ => {}
            }
        }
        return Err(unclosed());
    } else {
        return Ok(None);
    };
    let length = content[start..].find(&close).ok_or_else(unclosed)?;
    Ok(Some(text(content, start, start + length, close.len())))
}

fn text(content: &str, start: usize, end: usize, close: usize) -> (Text, usize) {
    let text = Text {
        value: content[start..end].to_string(),
        span: start..end,
    };
    (text, end + close)
}
