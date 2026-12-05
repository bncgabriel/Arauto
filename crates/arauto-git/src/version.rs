use std::fmt;

/// Versão mínima suportada do `git` do sistema.
pub const MIN_GIT_VERSION: GitVersion = GitVersion {
    major: 2,
    minor: 34,
    patch: 0,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct GitVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl GitVersion {
    /// Lê a saída de `git --version`, por exemplo `git version 2.53.0`,
    /// `git version 2.45.1.windows.1` ou `git version 2.39.3 (Apple Git-146)`.
    pub fn parse(output: &str) -> Option<Self> {
        let rest = output.trim().strip_prefix("git version ")?;
        let mut nums = rest
            .split(|c: char| c == '.' || c.is_whitespace())
            .map(|p| {
                p.trim_end_matches(|c: char| !c.is_ascii_digit())
                    .parse::<u32>()
            });
        let major = nums.next()?.ok()?;
        let minor = nums.next()?.ok()?;
        let patch = nums.next().and_then(Result::ok).unwrap_or(0);
        Some(Self {
            major,
            minor,
            patch,
        })
    }
}

impl fmt::Display for GitVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_formats() {
        let v = |a, b, c| GitVersion {
            major: a,
            minor: b,
            patch: c,
        };
        assert_eq!(GitVersion::parse("git version 2.53.0\n"), Some(v(2, 53, 0)));
        assert_eq!(
            GitVersion::parse("git version 2.45.1.windows.1"),
            Some(v(2, 45, 1))
        );
        assert_eq!(
            GitVersion::parse("git version 2.39.3 (Apple Git-146)"),
            Some(v(2, 39, 3))
        );
        assert_eq!(
            GitVersion::parse("git version 2.50.0-rc1"),
            Some(v(2, 50, 0))
        );
        assert_eq!(GitVersion::parse("git version 2.34"), Some(v(2, 34, 0)));
        assert_eq!(GitVersion::parse("hub version 1.0"), None);
    }

    #[test]
    fn compares_against_minimum() {
        assert!(GitVersion::parse("git version 2.33.9").unwrap() < MIN_GIT_VERSION);
        assert!(GitVersion::parse("git version 2.34.0").unwrap() >= MIN_GIT_VERSION);
        assert!(GitVersion::parse("git version 3.0.0").unwrap() >= MIN_GIT_VERSION);
    }
}
