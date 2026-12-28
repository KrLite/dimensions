use crate::mods::NeoForge;
use serde::Deserialize;
use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, BufReader, Read, Seek, SeekFrom},
};
use zip::ZipArchive;

const DESCRIPTOR: &str = "META-INF/neoforge.mods.toml";
const MANIFEST: &str = "META-INF/MANIFEST.MF";
const JAR_VERSION: &str = "${file.jarVersion}";
const LIMIT: u64 = 1024 * 1024;

#[derive(Debug, Deserialize)]
pub(crate) struct Entry {
    #[serde(rename = "modId")]
    pub id: String,
    #[serde(default, rename = "displayName")]
    pub name: String,
    pub version: String,
    #[serde(skip)]
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Descriptor {
    mods: Vec<Entry>,
    #[serde(default)]
    dependencies: HashMap<String, Vec<Dependency>>,
}

#[derive(Debug, Deserialize)]
struct Dependency {
    #[serde(rename = "modId")]
    id: String,
    #[serde(default, rename = "versionRange")]
    range: String,
    #[serde(default, rename = "type")]
    kind: Kind,
    #[serde(default)]
    side: Side,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    #[default]
    Required,
    Optional,
    Incompatible,
    Discouraged,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq)]
#[serde(rename_all = "UPPERCASE")]
enum Side {
    #[default]
    Both,
    Client,
    Server,
}

// Bound the index before zip allocates it. Its name map collapses duplicate entries.
fn directory(mut file: &File) -> io::Result<(usize, u64)> {
    let len = file.metadata()?.len();
    let start = len.saturating_sub(22 + u16::MAX as u64);
    file.seek(SeekFrom::Start(start))?;
    let mut tail = vec![0; (len - start) as usize];
    file.read_exact(&mut tail)?;
    for (offset, end) in tail.windows(22).enumerate().rev() {
        if !end.starts_with(b"PK\x05\x06") {
            continue;
        }
        let word = |i: usize| u16::from_le_bytes([end[i], end[i + 1]]) as usize;
        let dword = |i: usize| u32::from_le_bytes(end[i..i + 4].try_into().unwrap()) as u64;
        if offset + 22 + word(20) != tail.len() {
            continue;
        }
        let count = word(10);
        if dword(4) == 0
            && word(8) == count
            && (1..=50_000).contains(&count)
            && dword(12) <= 16 * LIMIT
            && dword(16) + dword(12) == start + offset as u64
        {
            return Ok((count, dword(16)));
        }
        break;
    }
    Err(io::Error::other("Invalid or oversized JAR directory"))
}

fn check_path(file: &File, offset: u64, name: &str) -> io::Result<()> {
    if name.len() > 1024
        || name.contains(['\\', ':'])
        || name.chars().any(char::is_control)
        || name
            .strip_suffix('/')
            .unwrap_or(name)
            .split('/')
            .any(|part| matches!(part, "" | "." | ".."))
    {
        return Err(io::Error::other("Unsafe JAR entry path"));
    }
    // A streaming JAR reader sees the local name, not the central directory's.
    let mut header = [0; 4 + 1024];
    let bytes = &mut header[..4 + name.len()];
    #[cfg(unix)]
    std::os::unix::fs::FileExt::read_exact_at(file, bytes, offset + 26)?;
    #[cfg(not(unix))]
    {
        let mut reader = file;
        let position = reader.stream_position()?;
        reader.seek(SeekFrom::Start(offset + 26))?;
        reader.read_exact(bytes)?;
        reader.seek(SeekFrom::Start(position))?;
    }
    if u16::from_le_bytes([bytes[0], bytes[1]]) as usize != name.len()
        || &bytes[4..] != name.as_bytes()
    {
        return Err(io::Error::other("Mismatched JAR entry names"));
    }
    Ok(())
}

fn read_text(jar: &mut ZipArchive<BufReader<&File>>, name: &str) -> io::Result<String> {
    let entry = jar
        .by_name(name)
        .map_err(|e| io::Error::other(format!("Cannot read {name}: {e}")))?;
    let size = entry.size();
    if !entry.is_file() || size > LIMIT {
        return Err(io::Error::other(format!("Invalid {name} entry")));
    }
    let mut text = String::with_capacity(size as usize);
    entry.take(size + 1).read_to_string(&mut text)?;
    if text.len() as u64 != size {
        return Err(io::Error::other(format!("Incorrect {name} size")));
    }
    Ok(text)
}

fn jar_version(manifest: &str) -> io::Result<String> {
    // Only the main section applies to the JAR. A leading space folds a long header.
    let mut lines = manifest
        .lines()
        .take_while(|line| !line.is_empty())
        .peekable();
    let mut version = None;
    while let Some(line) = lines.next() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if key.eq_ignore_ascii_case("Implementation-Version") {
            if version.is_some() {
                return Err(io::Error::other("Duplicate JAR Implementation-Version"));
            }
            let mut value = value.trim_start().to_owned();
            while let Some(next) = lines.next_if(|s| s.starts_with(' ')) {
                value.push_str(&next[1..]);
            }
            version = Some(value);
        }
    }
    version
        .filter(|v| valid_version(v))
        .ok_or_else(|| io::Error::other("Missing or invalid JAR Implementation-Version"))
}

fn valid_id(id: &str) -> bool {
    (2..=64).contains(&id.len())
        && id.as_bytes()[0].is_ascii_lowercase()
        && id
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_'))
}

fn valid_version(version: &str) -> bool {
    (1..=256).contains(&version.len())
        && version.as_bytes()[0].is_ascii_alphanumeric()
        && version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
}

impl NeoForge {
    fn platform(&self, id: &str) -> Option<&str> {
        match id {
            "minecraft" => Some(&self.minecraft),
            "neoforge" => Some(&self.version),
            _ => None,
        }
    }
}

pub(crate) fn inspect(file: &File, target: &NeoForge) -> io::Result<Vec<Entry>> {
    let (count, end) = directory(file)?;
    let mut jar = ZipArchive::new(BufReader::new(file))?;
    if jar.len() != count {
        return Err(io::Error::other("Duplicate JAR entries"));
    }
    for i in 0..count {
        let entry = jar.by_index_raw(i)?;
        let kind = entry.unix_mode().unwrap_or(0) & 0o170000;
        let expected = if entry.is_dir() { 0o040000 } else { 0o100000 };
        if (kind != 0 && kind != expected)
            || (entry.is_dir() && entry.size() != 0)
            || entry.data_start().saturating_add(entry.compressed_size()) > end
            || entry.name_raw() != entry.name().as_bytes()
        {
            return Err(io::Error::other("Unsafe JAR entry"));
        }
        check_path(file, entry.header_start(), entry.name())?;
    }

    let Descriptor {
        mut mods,
        mut dependencies,
    } = toml::from_str(&read_text(&mut jar, DESCRIPTOR)?)
        .map_err(|e| io::Error::other(format!("Invalid {DESCRIPTOR}: {}", e.message())))?;
    if mods.is_empty() {
        return Err(io::Error::other("No NeoForge mods declared"));
    }
    let mut ids = HashSet::with_capacity(mods.len());
    let mut implementation: Option<String> = None;
    for entry in &mut mods {
        let id = entry.id.as_str();
        if !valid_id(id) || target.platform(id).is_some() {
            return Err(io::Error::other("Invalid or reserved NeoForge mod ID"));
        }
        if !ids.insert(id) {
            return Err(io::Error::other(format!("Duplicate NeoForge mod ID: {id}")));
        }
        if entry.name.len() > 256 || entry.name.chars().any(char::is_control) {
            return Err(io::Error::other(format!("Invalid display name for {id}")));
        }
        if entry.name.trim().is_empty() {
            entry.name.clone_from(&entry.id);
        }
        if let Some(start) = entry.version.find(JAR_VERSION) {
            let version: &str = match &implementation {
                Some(value) => value,
                None => implementation.insert(jar_version(&read_text(&mut jar, MANIFEST)?)?),
            };
            entry
                .version
                .replace_range(start..start + JAR_VERSION.len(), version);
        }
        if !valid_version(&entry.version) {
            return Err(io::Error::other(format!("Invalid version for {id}")));
        }
        entry.dependencies = dependencies.remove(id).unwrap_or_default();
        entry
            .dependencies
            .retain(|dep| dep.side != Side::Server && dep.kind != Kind::Discouraged);
        for dep in &entry.dependencies {
            if !valid_id(&dep.id) {
                return Err(io::Error::other(format!("Invalid dependency ID for {id}")));
            }
            dep.check(id, target.platform(&dep.id))?;
        }
    }
    if !dependencies.is_empty() {
        return Err(io::Error::other("Dependencies declared for an unknown mod"));
    }
    Ok(mods)
}

pub(crate) fn validate(entries: &[Entry], target: &NeoForge) -> io::Result<()> {
    let mut versions = HashMap::with_capacity(entries.len());
    for entry in entries {
        if versions
            .insert(entry.id.as_str(), entry.version.as_str())
            .is_some()
        {
            return Err(io::Error::other(format!(
                "Duplicate NeoForge mod ID: {}",
                entry.id
            )));
        }
    }
    for entry in entries {
        for dep in &entry.dependencies {
            if target.platform(&dep.id).is_some() {
                continue;
            }
            if let Some(&version) = versions.get(dep.id.as_str()) {
                dep.check(&entry.id, Some(version))?;
            } else if dep.kind == Kind::Required {
                return Err(io::Error::other(format!(
                    "{} requires missing mod {}",
                    entry.id, dep.id
                )));
            }
        }
    }
    Ok(())
}

impl Dependency {
    // During inspection external mods aren't known yet, but their ranges must still parse.
    fn check(&self, owner: &str, version: Option<&str>) -> io::Result<()> {
        let matches = in_range(&self.range, version).ok_or_else(|| {
            io::Error::other(format!(
                "Invalid version range for {owner} dependency {}",
                self.id
            ))
        })?;
        if let Some(version) = version {
            let conflict = self.kind == Kind::Incompatible;
            if matches == conflict {
                let reason = if conflict {
                    "conflicts with"
                } else {
                    "requires"
                };
                return Err(io::Error::other(format!(
                    "{owner} {reason} {} {} (found {version})",
                    self.id, self.range
                )));
            }
        }
        Ok(())
    }
}

// Maven restrictions: singleton [v], bounded/open intervals and comma-separated unions.
fn in_range(spec: &str, version: Option<&str>) -> Option<bool> {
    if spec.len() > 1024 || spec.chars().any(char::is_control) {
        return None;
    }
    let mut rest = spec.trim();
    if matches!(rest, "" | "*") {
        return Some(true);
    }
    if valid_version(rest) {
        return Some(version.is_some_and(|v| compare(v, rest).is_eq()));
    }
    let mut found = false;
    loop {
        let lower_closed = match rest.as_bytes().first()? {
            b'[' => true,
            b'(' => false,
            _ => return None,
        };
        let end = rest.find([']', ')'])?;
        let upper_closed = rest.as_bytes()[end] == b']';
        let body = rest[1..end].trim();
        if let Some((lo, hi)) = body.split_once(',') {
            let (lo, hi) = (lo.trim(), hi.trim());
            if (lo.is_empty() && lower_closed)
                || (hi.is_empty() && upper_closed)
                || (!lo.is_empty() && !valid_version(lo))
                || (!hi.is_empty() && !valid_version(hi))
            {
                return None;
            }
            if !lo.is_empty() && !hi.is_empty() {
                let order = compare(lo, hi);
                if order.is_gt() || (order.is_eq() && !(lower_closed && upper_closed)) {
                    return None;
                }
            }
            if let Some(v) = version {
                let admits = |bound: &str, closed: bool, direction: Ordering| {
                    if bound.is_empty() {
                        return true;
                    }
                    let order = compare(v, bound);
                    order == direction || (closed && order.is_eq())
                };
                found |= admits(lo, lower_closed, Ordering::Greater)
                    && admits(hi, upper_closed, Ordering::Less);
            }
        } else if lower_closed && upper_closed && valid_version(body) {
            found |= version.is_some_and(|v| compare(v, body).is_eq());
        } else {
            return None;
        }
        rest = rest[end + 1..].trim_start();
        if rest.is_empty() {
            return Some(found);
        }
        rest = rest.strip_prefix(',')?.trim_start();
    }
}

fn parts(mut version: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        version = version.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
        let numeric = version.as_bytes().first()?.is_ascii_digit();
        let len = version
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() && b.is_ascii_digit() == numeric)
            .count();
        let (part, rest) = version.split_at(len);
        version = rest;
        Some(part)
    })
}

fn qualifier(s: &str) -> (usize, &str) {
    const GROUPS: &[&[&str]] = &[
        &["alpha", "a"],
        &["beta", "b"],
        &["milestone", "m"],
        &["rc", "cr"],
        &["snapshot"],
        &["", "ga", "final", "release"],
        &["sp"],
    ];
    for (rank, names) in GROUPS.iter().enumerate() {
        if names.iter().any(|name| s.eq_ignore_ascii_case(name)) {
            return (rank, "");
        }
    }
    (GROUPS.len(), s)
}

fn compare(a: &str, b: &str) -> Ordering {
    let mut a = parts(a).peekable();
    let mut b = parts(b).peekable();
    let numeric = |s: &&str| s.as_bytes()[0].is_ascii_digit();
    while a.peek().is_some() || b.peek().is_some() {
        let order = if a.peek().is_some_and(numeric) || b.peek().is_some_and(numeric) {
            // Missing numeric components are zero. Compare without integer overflow.
            let x = a
                .next_if(numeric)
                .unwrap_or_default()
                .trim_start_matches('0');
            let y = b
                .next_if(numeric)
                .unwrap_or_default()
                .trim_start_matches('0');
            x.len().cmp(&y.len()).then_with(|| x.cmp(y))
        } else {
            let (x, left) = qualifier(a.next().unwrap_or_default());
            let (y, right) = qualifier(b.next().unwrap_or_default());
            x.cmp(&y).then_with(|| {
                left.bytes()
                    .map(|c| c.to_ascii_lowercase())
                    .cmp(right.bytes().map(|c| c.to_ascii_lowercase()))
            })
        };
        if !order.is_eq() {
            return order;
        }
    }
    Ordering::Equal
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    const LEAF: &str = "[[mods]]\nmodId='leaf'\nversion='1.10'\n";

    fn jar(files: &[(&str, &str)]) -> File {
        let mut writer = ZipWriter::new(tempfile::tempfile().unwrap());
        for &(name, text) in files {
            writer
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(text.as_bytes()).unwrap();
        }
        writer.finish().unwrap()
    }

    fn target() -> NeoForge {
        NeoForge {
            minecraft: "26.4.1".into(),
            version: "26.4.1.7-beta".into(),
        }
    }

    fn parse(text: &str) -> io::Result<Vec<Entry>> {
        inspect(&jar(&[(DESCRIPTOR, text)]), &target())
    }

    #[test]
    fn reads_all_mods_and_unfolds_only_the_main_manifest_version() {
        let text = r#"
            modLoader = "javafml"
            [[mods]]
            modId = "leaf"
            displayName = "Maple Leaf"
            version = "${file.jarVersion}"
            [[mods]]
            modId = "tree_2"
            version = "${file.jarVersion}+mc26.3"
            [[dependencies.tree_2]]
            modId = "leaf"
            versionRange = "[1.10]"
        "#;
        let manifest = "Manifest-Version: 1.0\r\nimplementation-version: 1.\r\n 10\r\n\r\nName: other\r\nImplementation-Version: 9\r\n";
        let entries =
            inspect(&jar(&[(DESCRIPTOR, text), (MANIFEST, manifest)]), &target()).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].id, "leaf");
        assert_eq!(entries[0].name, "Maple Leaf");
        assert_eq!(entries[0].version, "1.10");
        assert_eq!(entries[1].name, "tree_2");
        assert_eq!(entries[1].version, "1.10+mc26.3");
        validate(&entries, &target()).unwrap();
        assert!(parse(text).is_err());
        let named = "Manifest-Version: 1.0\n\nName: leaf\nImplementation-Version: 1.10\n";
        assert!(inspect(&jar(&[(DESCRIPTOR, text), (MANIFEST, named)]), &target()).is_err());
    }

    #[test]
    fn rejects_unsafe_members_and_oversized_metadata() {
        for path in [
            "../evil", "a/../b", "a//b", "/abs", "C:/abs", "a\\b", "./bad",
        ] {
            assert!(
                inspect(&jar(&[(DESCRIPTOR, LEAF), (path, "")]), &target()).is_err(),
                "{path}"
            );
        }
        let mut file = jar(&[("ok/file", ""), (DESCRIPTOR, LEAF)]);
        file.seek(SeekFrom::Start(30)).unwrap();
        file.write_all(b"../file").unwrap();
        assert!(inspect(&file, &target()).is_err());
        let padding = " ".repeat(LIMIT as usize);
        assert!(parse(&format!("{LEAF}{padding}")).is_err());
        let text = LEAF.replace("1.10", JAR_VERSION);
        let manifest = format!("Implementation-Version: 1.0\n\n{padding}");
        let file = jar(&[(DESCRIPTOR, &text), (MANIFEST, &manifest)]);
        assert!(inspect(&file, &target()).is_err());
    }

    #[test]
    fn rejects_invalid_descriptors_and_duplicate_ids() {
        for bad in [
            "[[mods]",
            "mods=[]",
            "[[mods]]\nmodId='leaf'",
            &LEAF.replace("leaf", "bad-id"),
            &LEAF.replace("leaf", "minecraft"),
            &LEAF.replace("leaf", "neoforge"),
            &LEAF.replace("1.10", "${unresolved}"),
            &LEAF.replace("1.10", ""),
            &format!("{LEAF}{LEAF}"),
            &format!("{LEAF}[[dependencies.other]]\nmodId='leaf'"),
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        let mut entries = parse(LEAF).unwrap();
        entries.extend(parse(&LEAF.replace("1.10", "2")).unwrap());
        let error = validate(&entries, &target()).unwrap_err();
        assert!(error.to_string().contains("leaf"));
    }

    #[test]
    fn checks_client_platform_ranges_during_inspection() {
        let inspect_ranges = |minecraft: &str, end: char| {
            parse(&format!(
                r#"{LEAF}
                [[dependencies.leaf]]
                modId = "minecraft"
                side = "CLIENT"
                versionRange = "{minecraft}"
                [[dependencies.leaf]]
                modId = "neoforge"
                versionRange = "[26.4.1.1-beta,26.4.1.7-beta{end}"
                [[dependencies.leaf]]
                modId = "minecraft"
                side = "SERVER"
                versionRange = "[1.20]"
            "#
            ))
        };
        let entries = inspect_ranges("[26.4.1,26.5)", ']').unwrap();
        validate(&entries, &target()).unwrap();
        assert!(inspect_ranges("(26.4.1,26.5)", ']').is_err());
        assert!(inspect_ranges("[26.4.1,26.5)", ')').is_err());
        assert!(inspect_ranges("[26.5,26.4.1)", ']').is_err());
    }

    #[test]
    fn resolves_required_optional_and_conflicting_client_dependencies() {
        let consumer = |kind: &str, range: &str, side: &str| {
            parse(&format!(
                r#"
                [[mods]]
                modId = "tree"
                version = "1"
                [[dependencies.tree]]
                modId = "leaf"
                type = "{kind}"
                side = "{side}"
                versionRange = "{range}"
            "#
            ))
            .unwrap()
        };
        for (kind, range, side, missing, present) in [
            ("required", "[1.9,2)", "BOTH", false, true),
            ("required", "[2,)", "CLIENT", false, false),
            ("required", "[2,)", "SERVER", true, true),
            ("optional", "[2,)", "BOTH", true, false),
            ("optional", "[1.10]", "CLIENT", true, true),
            ("incompatible", "(,1.10]", "CLIENT", true, false),
            ("incompatible", "(,1.10)", "BOTH", true, true),
            ("incompatible", "", "BOTH", true, false),
            ("discouraged", "[1,)", "BOTH", true, true),
        ] {
            let mut entries = consumer(kind, range, side);
            let valid = |entries: &[Entry]| validate(entries, &target()).is_ok();
            assert_eq!(valid(&entries), missing, "{kind} {range} {side}");
            entries.extend(parse(LEAF).unwrap());
            assert_eq!(valid(&entries), present, "{kind} {range} {side}");
        }
    }

    #[test]
    fn handles_zero_padding_qualifiers_unions_and_malformed_intervals() {
        for (range, version, expected) in [
            ("[26.3.0]", "26.3", true),
            ("[1.0,)", "1.0-rc1", false),
            ("[1.0-beta2,1.0)", "1.0-beta10", true),
            ("(,1.0], [1.2,)", "1.1", false),
            ("(,1.0], [1.2,)", "1.2", true),
        ] {
            assert_eq!(in_range(range, Some(version)), Some(expected), "{range}");
        }
        for bad in ["[1", "(1)", "[2,1]", "[1,2,3]", "[1],", "[1]junk", "(1,1]"] {
            assert_eq!(in_range(bad, Some("1")), None, "{bad}");
        }
    }
}
