use std::cmp::Ordering;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Requirement {
    pub line: usize,
    pub parent: String,
    pub target: String,
    pub id: String,
    pub constraint: String,
    pub installed: Option<String>,
}

const MAX_REQUIREMENTS: usize = 32;

pub(crate) fn valid_id(id: &str) -> bool {
    (2..=64).contains(&id.len())
        && id.as_bytes()[0].is_ascii_lowercase()
        && id
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_'))
}

fn parent(text: &str) -> Option<String> {
    let text = text.strip_prefix('\'')?;
    let (name, version) = if let Some((name, rest)) = text.rsplit_once("' (") {
        let (id, version) = rest.split_once(") ")?;
        if !valid_id(id) || version.is_empty() {
            return None;
        }
        (name, version)
    } else if let Some(name) = text.strip_suffix('\'') {
        (name, "")
    } else {
        text.rsplit_once("' ")?
    };
    if name.trim().is_empty() || version.contains(char::is_whitespace) {
        return None;
    }
    Some(if version.is_empty() {
        name.into()
    } else {
        format!("{name} {version}")
    })
}

fn target(text: &str) -> Option<(&str, &str)> {
    // Loader only knows the dependency ID when there is no matching candidate.
    if valid_id(text) {
        return Some((text, text));
    }
    let (name, id) = text.strip_suffix(')')?.rsplit_once(" (")?;
    let name = name
        .strip_prefix("mod ")
        .or_else(|| name.strip_prefix("Mod "))
        .unwrap_or(name);
    let name = if let Some(quoted) = name.strip_prefix('\'') {
        quoted.strip_suffix('\'')?
    } else {
        name
    };
    (valid_id(id) && !name.trim().is_empty()).then_some((name, id))
}

fn parse_line(line: usize, record: &str) -> Option<Requirement> {
    if record.len() > 2048 || !record.contains(" requires ") || record.contains("[redacted]") {
        return None;
    }
    let mut text = record.trim_matches([' ', '\t']);
    while let Some(prefix) = text.strip_prefix('[') {
        let (_, rest) = prefix.split_once(']')?;
        text = rest
            .strip_prefix(':')
            .unwrap_or(rest)
            .trim_start_matches([' ', '\t']);
    }
    let text = text
        .strip_prefix("- ")
        .unwrap_or(text)
        .strip_prefix("Mod ")?;
    if text.chars().any(char::is_control) || crate::diagnostics::redact(record) != record {
        return None;
    }
    let (source, rest) = text.split_once(" requires ")?;
    let (constraint, rest) = rest.split_once(" of ")?;
    if constraint.is_empty() {
        return None;
    }
    let (dependency, installed) = if let Some(dep) = rest.strip_suffix(", which is missing!") {
        (dep, None)
    } else {
        let rest = rest.strip_suffix('!')?;
        let (dep, versions) = rest
            .rsplit_once(", but only the wrong version is present: ")
            .or_else(|| rest.rsplit_once(", but only the wrong versions are present: "))?;
        if versions.trim().is_empty() {
            return None;
        }
        (dep, Some(versions))
    };
    let (target, id) = target(dependency)?;
    Some(Requirement {
        line,
        parent: parent(source)?,
        target: target.into(),
        id: id.into(),
        constraint: constraint.into(),
        installed: installed.map(String::from),
    })
}

pub fn parse(log: &str) -> Vec<Requirement> {
    let mut rows = Vec::new();
    for (line, record) in log.lines().enumerate() {
        if let Some(issue) = parse_line(line, record) {
            // Never decide compatibility from a truncated set of constraints.
            if rows.len() == MAX_REQUIREMENTS {
                return Vec::new();
            }
            rows.push(issue);
        }
    }
    rows
}

pub fn can_install(r: &Requirement) -> bool {
    r.installed
        .as_ref()
        .is_none_or(|v| Version::parse(v).is_some() && !accepts(r, v))
        && valid_id(&r.id)
        && !matches!(
            r.id.as_str(),
            "minecraft"
                | "java"
                | "fabricloader"
                | "fabric-loader"
                | "quilt_loader"
                | "quilt-loader"
                | "quiltloader"
                | "forge"
                | "neoforge"
        )
        && constraint(&r.constraint).is_some()
}

pub fn accepts(r: &Requirement, version: &str) -> bool {
    let Some(rule) = constraint(&r.constraint) else {
        return false;
    };
    Version::parse(version).is_some_and(|v| v.pre != Some("") && rule.accepts(v))
}

#[derive(Clone, Copy)]
struct Version<'a> {
    core: &'a str,
    pre: Option<&'a str>,
}

fn identifiers(text: &str) -> bool {
    text.split('.').all(|part| {
        !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

fn decimal(text: &str) -> bool {
    !text.is_empty()
        && (text == "0" || !text.starts_with('0'))
        && text.bytes().all(|b| b.is_ascii_digit())
}

fn number(text: &str) -> bool {
    decimal(text) && text.parse::<i32>().is_ok()
}

// Numeric prerelease identifiers precede text and need not fit in an integer.
fn pre_key(part: &str) -> (bool, usize, &str) {
    if decimal(part) {
        (false, part.len(), part)
    } else {
        (true, 0, part)
    }
}

impl<'a> Version<'a> {
    fn parse(text: &'a str) -> Option<Self> {
        let text = match text.split_once('+') {
            Some((base, build)) if identifiers(build) => base,
            Some(_) => return None,
            None => text,
        };
        let (core, pre) = match text.split_once('-') {
            // Loader uses an empty prerelease as the lower edge of a version family.
            Some((core, pre)) if pre.is_empty() || identifiers(pre) => (core, Some(pre)),
            Some(_) => return None,
            None => (text, None),
        };
        core.split('.').all(number).then_some(Self { core, pre })
    }

    fn cmp(self, other: Self) -> Ordering {
        // Fabric zero-pads short cores, compares numeric identifiers numerically,
        // and ignores build metadata even for exact requirements.
        let parts = |v: Self| {
            v.core
                .trim_end_matches(".0")
                .split('.')
                .map(|n| (n.len(), n))
        };
        parts(self)
            .cmp(parts(other))
            .then_with(|| match (self.pre, other.pre) {
                (Some(a), Some(b)) => a
                    .split_terminator('.')
                    .map(pre_key)
                    .cmp(b.split_terminator('.').map(pre_key)),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            })
    }
}

enum Constraint<'a> {
    Any,
    Exact(Version<'a>),
    Min(Version<'a>, bool),
    Max(Version<'a>, bool),
    Between(Version<'a>, bool, Version<'a>, bool),
    Family(&'a str, Option<&'a str>),
}

impl Constraint<'_> {
    fn accepts(self, v: Version<'_>) -> bool {
        let above = |min, inclusive| match v.cmp(min) {
            Ordering::Equal => inclusive,
            order => order.is_gt(),
        };
        let below = |max, inclusive| match v.cmp(max) {
            Ordering::Equal => inclusive,
            order => order.is_lt(),
        };
        match self {
            Self::Any => true,
            Self::Exact(exact) => v.cmp(exact).is_eq(),
            Self::Min(min, inc) => above(min, inc),
            Self::Max(max, inc) => below(max, inc),
            Self::Between(min, left, max, right) => above(min, left) && below(max, right),
            Self::Family(major, minor) => {
                let mut parts = v.core.split('.');
                parts.next() == Some(major)
                    && minor.is_none_or(|n| parts.next().unwrap_or("0") == n)
            }
        }
    }
}

fn family(text: &str) -> Option<Constraint<'_>> {
    let mut parts = text.split('.');
    let major = parts.next()?;
    let minor = parts.next();
    if !number(major) || minor.is_some_and(|n| !number(n)) || parts.next().is_some() {
        return None;
    }
    Some(Constraint::Family(major, minor))
}

fn predicate(term: &str, version: Option<Version<'_>>) -> Option<bool> {
    use Constraint::*;
    let rule = if let Some(v) = term.strip_prefix(">=") {
        Min(Version::parse(v)?, true)
    } else if let Some(v) = term.strip_prefix("<=") {
        Max(Version::parse(v)?, true)
    } else if let Some(v) = term.strip_prefix('>') {
        Min(Version::parse(v)?, false)
    } else if let Some(v) = term.strip_prefix('<') {
        Max(Version::parse(v)?, false)
    } else if let Some(v) = term.strip_prefix(['~', '^']) {
        // Fabric's ^ retains the major even for 0.x; ~ also retains the minor.
        let min = Version::parse(v)?;
        let mut parts = min.core.split('.');
        let major = parts.next()?;
        let minor = term.starts_with('~').then(|| parts.next().unwrap_or("0"));
        return Some(
            version.is_some_and(|v| Min(min, true).accepts(v) && Family(major, minor).accepts(v)),
        );
    } else {
        let v = term.strip_prefix('=').unwrap_or(term);
        if let Some((base, "x" | "X" | "*")) = v.rsplit_once('.') {
            family(base)?
        } else {
            Exact(Version::parse(v)?)
        }
    };
    Some(version.is_some_and(|v| rule.accepts(v)))
}

// A missing version still requires a recognizable predicate. Unknown syntax or
// an opaque installed version must not turn into a diagnosis or an enable action.
pub(crate) fn fabric_matches(spec: &serde_json::Value, version: Option<&str>) -> Option<bool> {
    let alternatives = match spec {
        serde_json::Value::String(_) => std::slice::from_ref(spec),
        serde_json::Value::Array(items) if (1..=32).contains(&items.len()) => items.as_slice(),
        _ => return None,
    };
    let parsed = version
        .and_then(Version::parse)
        .filter(|v| v.pre != Some(""));
    let mut unknown = false;
    for item in alternatives {
        let text = item.as_str()?;
        if text.len() > 512 || text.trim().is_empty() || text.chars().any(char::is_control) {
            return None;
        }
        let mut matches = true;
        for term in text.split_ascii_whitespace() {
            if term == "*" {
                matches &= version.is_some();
            } else if let Some(result) = predicate(term, parsed) {
                matches &= result;
                unknown |= version.is_some() && parsed.is_none();
            } else {
                unknown = true;
                matches = false;
            }
        }
        if matches {
            return Some(true);
        }
    }
    (!unknown).then_some(false)
}

fn endpoint(text: &str) -> Option<(Version<'_>, bool)> {
    if let Some(v) = text.strip_suffix(" (inclusive)") {
        Some((Version::parse(v)?, true))
    } else {
        Some((Version::parse(text.strip_suffix(" (exclusive)")?)?, false))
    }
}

fn constraint(text: &str) -> Option<Constraint<'_>> {
    use Constraint::*;
    Some(if text == "any version" {
        Any
    } else if let Some(text) = text.strip_prefix("version ") {
        if let Some(v) = text.strip_suffix(" or later") {
            Min(Version::parse(v)?, true)
        } else if let Some(v) = text.strip_suffix(" or earlier") {
            Max(Version::parse(v)?, true)
        } else {
            Exact(Version::parse(text)?)
        }
    } else if let Some(v) = text.strip_prefix("any version after ") {
        Min(Version::parse(v)?, false)
    } else if let Some(v) = text.strip_prefix("any version before ") {
        Max(Version::parse(v)?, false)
    } else if let Some(range) = text.strip_prefix("any version between ") {
        let (lower, upper) = range.split_once(" and ")?;
        let (min, left) = endpoint(lower)?;
        let (max, right) = endpoint(upper)?;
        let order = min.cmp(max);
        if order.is_gt() || (order.is_eq() && !(left && right)) {
            return None;
        }
        Between(min, left, max, right)
    } else {
        family(text.strip_prefix("any ")?.strip_suffix(".x version")?)?
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn missing(rule: &str) -> Requirement {
        let line = format!(
            "Mod 'Example' (example) 1.0 requires {rule} of 'Library' (library), which is missing!"
        );
        parse(&line).pop().unwrap()
    }

    #[test]
    fn fabric_predicates_combine_alternatives_and_conjunctions() {
        use serde_json::json;
        let range = json!([">=1.2-rc.2 <1.3-", "2.0.x"]);
        for v in ["1.2-rc.10", "1.2.4+mc1.21", "2", "2.0.1"] {
            assert_eq!(fabric_matches(&range, Some(v)), Some(true), "{v}");
        }
        for v in ["1.2-rc.1", "1.3-beta", "2.1"] {
            assert_eq!(fabric_matches(&range, Some(v)), Some(false), "{v}");
        }
        for (rule, yes, no) in [
            ("^0.2.1", "0.9", "1.0"),
            ("~1.21.1", "1.21.11", "1.22"),
            ("=2.0+build", "2", "2-rc"),
            (">1 <=2", "2", "1.0"),
            ("1.*", "1.2", "2"),
        ] {
            assert_eq!(fabric_matches(&json!(rule), Some(yes)), Some(true));
            assert_eq!(fabric_matches(&json!(rule), Some(no)), Some(false));
        }
        assert_eq!(fabric_matches(&json!("*"), Some("snapshot")), Some(true));
        assert_eq!(fabric_matches(&json!("*"), None), Some(false));
        assert_eq!(fabric_matches(&range, Some("snapshot")), None);
        for spec in [
            json!([]),
            json!(["1", "???"]),
            json!("1 || 2"),
            json!(" "),
            json!({}),
        ] {
            assert_eq!(fabric_matches(&spec, None), None);
            assert_eq!(fabric_matches(&spec, Some("3")), None);
        }
    }

    #[test]
    fn loader_details_preserve_locations_and_distinguish_installed_versions() {
        let log = "Incompatible mods found!\r\n\t - Install fabric-api, any version.\r\nMore details:\r\n\
            \t - Mod 'Mod Menu' (modmenu) 10.0.0 requires any version of fabric-api, which is missing!\r\n\
            \t - Mod 'Iris' (iris) 1.7.0+mc1.20.6 requires version 0.5.8 of mod 'Sodium' (sodium), but only the wrong version is present: 0.5.7+mc1.20.6!\r\n\
            \t - Mod 'Sodium' (sodium) 0.5.7 requires version 21 or later of 'OpenJDK 64-Bit Server VM' (java), but only the wrong version is present: 17!";
        let rows = parse(log);
        assert_eq!(rows.len(), 3);
        assert_eq!(
            rows[0],
            Requirement {
                line: 3,
                parent: "Mod Menu 10.0.0".into(),
                target: "fabric-api".into(),
                id: "fabric-api".into(),
                constraint: "any version".into(),
                installed: None,
            }
        );
        assert!(can_install(&rows[0]));
        assert!(accepts(&rows[0], "0.100.1+1.20.6"));
        assert!(!accepts(&rows[0], "1.0-"));
        assert!(!accepts(&rows[0], "1.0+invalid..build"));
        assert_eq!(rows[1].parent, "Iris 1.7.0+mc1.20.6");
        assert_eq!(rows[1].target, "Sodium");
        assert_eq!(rows[1].installed.as_deref(), Some("0.5.7+mc1.20.6"));
        assert!(can_install(&rows[1]));
        assert_eq!(rows[2].id, "java");
        assert_eq!(rows[2].installed.as_deref(), Some("17"));
    }

    #[test]
    fn named_missing_target_and_multiple_wrong_versions() {
        let rows = parse(
            "[12:30:00] [main/ERROR]: - Mod 'Farmer's Delight' (farmersdelight) 2.0 requires version 1.10 or later of Fabric API (fabric-api), which is missing!\n\
            Mod 'Example' (example) 1 requires version 4 of mod 'Library' (library), but only the wrong versions are present: 2/3!",
        );
        assert_eq!(rows[0].parent, "Farmer's Delight 2.0");
        assert_eq!(rows[0].target, "Fabric API");
        assert_eq!(rows[0].constraint, "version 1.10 or later");
        assert!(can_install(&rows[0]));
        assert!(accepts(&rows[0], "1.10.0+build.3"));
        assert!(!accepts(&rows[0], "1.9.99"));
        assert_eq!(rows[1].installed.as_deref(), Some("2/3"));
        assert!(!can_install(&rows[1]));
    }

    #[test]
    fn exact_builds_prereleases_and_numeric_components() {
        let exact = missing("version 2.1.0+mc1.21.1");
        assert!(accepts(&exact, "2.1+other-build"));
        for v in [
            "2.1.1",
            "2.1-rc.1",
            "v2.1",
            "2..1",
            "2.1+",
            "2.1+foo+bar",
            "2.1+foo bar",
            "2.1.2147483648",
        ] {
            assert!(!accepts(&exact, v), "{v}");
        }
        let minimum = missing("version 2.1-rc.10 or later");
        assert!(!accepts(&minimum, "2.1-rc.2"));
        assert!(accepts(&minimum, "2.1-rc.10+build"));
        assert!(accepts(&minimum, "2.1"));
    }

    #[test]
    fn loader_intervals_respect_both_ends() {
        for left in ["inclusive", "exclusive"] {
            for right in ["inclusive", "exclusive"] {
                let rule = format!("any version between 1.2 ({left}) and 2 ({right})");
                let r = missing(&rule);
                assert!(can_install(&r));
                assert_eq!(r.constraint, rule);
                assert_eq!(accepts(&r, "1.2+build"), left == "inclusive");
                assert!(accepts(&r, "1.10"));
                assert_eq!(accepts(&r, "2.0"), right == "inclusive");
                assert!(!accepts(&r, "2.0.1"));
            }
        }
        for (rule, yes, no) in [
            ("any version after 1", "1.1", "1.0"),
            ("any version before 2.0-", "1.9", "2.0-beta"),
            ("version 1.2 or earlier", "1.2", "1.3"),
            ("any 2.x version", "2.10", "3"),
            ("any 2.0.x version", "2", "2.1"),
        ] {
            let r = missing(rule);
            assert!(accepts(&r, yes), "{rule}");
            assert!(!accepts(&r, no), "{rule}");
        }
    }

    #[test]
    fn unknown_constraints_and_platform_dependencies_are_not_installable() {
        for rule in [
            "version 1 or version 2",
            "version >=1.0",
            "version 2.x",
            "an unsatisfiable version range",
            "any version between 1 and 2",
            "any version between 2 (inclusive) and 1 (exclusive)",
        ] {
            let r = missing(rule);
            assert_eq!(r.constraint, rule);
            assert!(!can_install(&r));
            assert!(!accepts(&r, "2"));
        }
        let mut r = missing("any version");
        for id in [
            "java",
            "minecraft",
            "fabricloader",
            "quilt_loader",
            "../bad",
        ] {
            r.id = id.into();
            assert!(!can_install(&r));
        }
    }

    #[test]
    fn ignores_unrelated_unsafe_and_partial_records_and_limits_output() {
        let line = "Mod 'Example' (example) 1 requires any version of library, which is missing!";
        for bad in [
            line.replace("requires", "recommends"),
            line.replace("library", "../library"),
            line.replace("Example", "[redacted]"),
            line.replace("Example", "--accessToken secret"),
            line.replace("Example", "bad\0name"),
            line.replace("missing!", "missing"),
            line.replace(
                "missing!",
                "disabled for this environment (client/server only)!",
            ),
            line.replace("Example", &"a".repeat(2048)),
        ] {
            assert!(parse(&bad).is_empty());
        }
        assert!(parse(&format!("[redacted]\n{line}\n").repeat(100)).is_empty());
        let rows = parse(&format!("[redacted]\n{line}\n").repeat(MAX_REQUIREMENTS));
        assert_eq!(rows.len(), MAX_REQUIREMENTS);
        assert_eq!(rows[0].line, 1);
    }
}
