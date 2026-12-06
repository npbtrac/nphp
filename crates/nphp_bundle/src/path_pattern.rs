//! The patterns that choose which files a bundle holds besides the PHP
//! files (`nphp compile --data <pattern>`).
//!
//! A pattern is matched against a file's path relative to the compiled
//! folder, `/`-separated, as `.gitignore` patterns are:
//!
//! - `*` matches any bytes except `/`, `?` one byte except `/`;
//! - `**` matches any bytes, `/` included (`wp-content/languages/**`);
//! - a pattern with no `/` is matched against the file's name alone, in
//!   any folder (`*.css`), and one with a `/` against the whole path.

/// One `--data` pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathPattern {
    pattern_bytes: Vec<u8>,
    is_name_only: bool,
}

impl PathPattern {
    /// A pattern from its text; a leading `/` is dropped (the pattern then
    /// matches from the folder's top).
    pub fn parse_pattern(pattern_text: &str) -> Self {
        let pattern_bytes = pattern_text.as_bytes();
        let is_rooted = pattern_bytes.first() == Some(&b'/');
        let pattern_bytes = pattern_bytes.strip_prefix(b"/").unwrap_or(pattern_bytes);
        Self {
            is_name_only: !is_rooted && !pattern_bytes.contains(&b'/'),
            pattern_bytes: pattern_bytes.to_vec(),
        }
    }

    /// Whether the file at `relative_path` matches.
    pub fn is_path_match(&self, relative_path: &[u8]) -> bool {
        let matched_bytes = if self.is_name_only {
            match relative_path
                .iter()
                .rposition(|path_byte| *path_byte == b'/')
            {
                Some(slash_index) => &relative_path[slash_index + 1..],
                None => relative_path,
            }
        } else {
            relative_path
        };
        match_glob_bytes(&self.pattern_bytes, matched_bytes)
    }
}

/// Glob matching with `*`, `**` and `?`, over every pair of positions
/// once (time proportional to the lengths' product, never exponential).
fn match_glob_bytes(pattern_bytes: &[u8], path_bytes: &[u8]) -> bool {
    // `is_reached[path_index]`: whether the pattern so far can match the
    // first `path_index` bytes of the path.
    let mut is_reached = vec![false; path_bytes.len() + 1];
    is_reached[0] = true;
    let mut pattern_index = 0;
    while pattern_index < pattern_bytes.len() {
        let mut next_reached = vec![false; path_bytes.len() + 1];
        match pattern_bytes[pattern_index] {
            b'*' => {
                let is_double_star = pattern_bytes.get(pattern_index + 1) == Some(&b'*');
                pattern_index += if is_double_star { 2 } else { 1 };
                for path_index in 0..=path_bytes.len() {
                    next_reached[path_index] = is_reached[path_index]
                        || (path_index > 0
                            && next_reached[path_index - 1]
                            && (is_double_star || path_bytes[path_index - 1] != b'/'));
                }
            }
            pattern_byte => {
                pattern_index += 1;
                for path_index in 0..path_bytes.len() {
                    let path_byte = path_bytes[path_index];
                    let is_byte_match = if pattern_byte == b'?' {
                        path_byte != b'/'
                    } else {
                        path_byte == pattern_byte
                    };
                    next_reached[path_index + 1] = is_reached[path_index] && is_byte_match;
                }
            }
        }
        is_reached = next_reached;
    }
    is_reached[path_bytes.len()]
}

#[cfg(test)]
mod tests {
    use super::PathPattern;

    fn is_matched(pattern_text: &str, relative_path: &str) -> bool {
        PathPattern::parse_pattern(pattern_text).is_path_match(relative_path.as_bytes())
    }

    #[test]
    fn test_name_pattern_matches_in_any_folder() {
        assert!(is_matched("*.css", "style.css"));
        assert!(is_matched("*.css", "wp-admin/css/about.css"));
        assert!(!is_matched("*.css", "wp-admin/css/about.css.map"));
        assert!(is_matched("readme.???", "docs/readme.txt"));
    }

    #[test]
    fn test_path_pattern_matches_from_the_top() {
        assert!(is_matched(
            "wp-content/languages/**",
            "wp-content/languages/de/a.mo"
        ));
        assert!(!is_matched(
            "wp-content/languages/**",
            "x/wp-content/languages/a.mo"
        ));
        assert!(is_matched("/robots.txt", "robots.txt"));
        assert!(!is_matched("/robots.txt", "a/robots.txt"));
        assert!(is_matched("assets/*.js", "assets/app.js"));
        assert!(!is_matched("assets/*.js", "assets/vendor/app.js"));
        assert!(is_matched("assets/**/*.js", "assets/vendor/app.js"));
        assert!(is_matched("**", "any/path/at/all"));
    }

    #[test]
    fn test_star_stops_at_a_slash() {
        assert!(!is_matched("a*b", "a/b"));
        assert!(is_matched("/a**b", "a/b"));
        assert!(!is_matched("a?b", "a/b"));
    }

    #[test]
    fn test_many_stars_stay_fast() {
        let pattern_text = "*a".repeat(200);
        let path_text = "a".repeat(5000) + "b";
        assert!(!is_matched(&pattern_text, &path_text));
        assert!(is_matched("**/*.js", "a/b/c.js"));
        assert!(is_matched("**/b/**", "a/b/c/d"));
    }
}
