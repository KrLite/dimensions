use super::*;

#[cfg(test)]
mod tests;
mod version;

pub(super) fn candidates(source: &Path) -> io::Result<Vec<Candidate>> {
    let Some(name) = source.file_name().and_then(|s| s.to_str()) else {
        return Ok(Vec::new());
    };
    if !source.is_absolute() || !safe_component(name) || name.eq_ignore_ascii_case(".minecraft") {
        return Ok(Vec::new());
    }
    Stamp::directory(source)?;
    let Some((config, settings)) = isolation(source)? else {
        return Ok(Vec::new());
    };
    let json = source.join(format!("{name}.json"));
    if optional(&json)?.is_none() {
        return Ok(Vec::new());
    }
    let Some((version, loader)) = version::parse(&read_metadata(&json)?, name) else {
        return Ok(Vec::new());
    };
    Ok(vec![Candidate {
        key: format!("{}:{name}", settings.format),
        name: name.to_owned(),
        version,
        loader,
        memory: settings.memory.filter(|m| (1024..=32768).contains(m)),
        format: settings.format,
        game: source.to_owned(),
        descriptors: vec![config, json],
        shared: false,
    }])
}

// Check every directory before looking up the next component. A leaf-only
// no-follow check would still allow PCL or .hmcl/config to redirect the read.
fn marker(source: &Path, relative: &str) -> io::Result<Option<PathBuf>> {
    let mut path = source.to_owned();
    let mut parts = relative.split('/').peekable();
    while let Some(part) = parts.next() {
        path.push(part);
        let Some(stamp) = optional(&path)? else {
            return Ok(None);
        };
        if stamp.directory != parts.peek().is_some() {
            return Err(io::Error::other("Invalid local instance metadata path"));
        }
    }
    Ok(Some(path))
}

struct Settings {
    format: &'static str,
    memory: Option<u32>,
}

fn isolation(source: &Path) -> io::Result<Option<(PathBuf, Settings)>> {
    let pcl = marker(source, "PCL/Setup.ini")?;
    let pack = marker(source, "modpack.cfg")?;
    let current = marker(source, ".hmcl/config/instance-game-settings.json")?;
    let legacy = marker(source, "hmclversion.cfg")?;
    let (path, settings) = if let Some(path) = pcl {
        if pack.is_some()
            || current.is_some()
            || legacy.is_some()
            || optional(&source.join(".pclignore"))?.is_some()
        {
            return Ok(None);
        }
        let settings = pcl_settings(&read_metadata(&path)?);
        (path, settings)
    } else if let Some(path) = pack {
        // HMCLGameRepository.computeRunDirectory forces the instance root for
        // modpacks, even when the normal running directory is inherited.
        let settings = modpack(&read_metadata(&path)?);
        (path, settings)
    } else if let Some(path) = current {
        let settings = hmcl_settings(&read_metadata(&path)?);
        (path, settings)
    } else if let Some(path) = legacy {
        // A migrated legacy file can outlive the active settings. Without
        // the latter, a migration receipt rules out relying on the old copy.
        if marker(
            source,
            ".hmcl/state/instance-game-settings.migration-receipt.json",
        )?
        .is_some()
        {
            return Ok(None);
        }
        let settings = legacy_settings(&read_metadata(&path)?);
        (path, settings)
    } else {
        return Ok(None);
    };
    Ok(settings.map(|s| (path, s)))
}

fn object<'a, T: Deserialize<'a>>(text: &'a str) -> Option<T> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if !text.trim_start().starts_with('{') {
        return None;
    }
    serde_json::from_str(text).ok()
}

fn legacy_settings(text: &str) -> Option<Settings> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Directory<'a> {
        Ordinal(u32),
        Name(&'a str),
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Legacy<'a> {
        uses_global: bool,
        #[serde(borrow)]
        game_dir_type: Directory<'a>,
        auto_memory: Option<bool>,
        max_memory: Option<u32>,
    }
    let cfg: Legacy = object(text)?;
    let isolated = match cfg.game_dir_type {
        Directory::Ordinal(n) => n == 1,
        Directory::Name(s) => s.eq_ignore_ascii_case("VERSION_FOLDER"),
    };
    (!cfg.uses_global && isolated).then_some(Settings {
        format: "HMCL",
        memory: cfg.max_memory.filter(|_| cfg.auto_memory == Some(false)),
    })
}

fn hmcl_settings(text: &str) -> Option<Settings> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct InstanceSettings<'a> {
        #[serde(rename = "$schema")]
        schema: &'a str,
        override_properties: Vec<&'a str>,
        running_directory: &'a str,
        auto_memory: Option<bool>,
        max_memory: Option<u32>,
    }
    let cfg: InstanceSettings = object(text)?;
    let overrides = cfg.override_properties;
    if !matches!(
        cfg.schema,
        "https://schemas.glavo.site/hmcl/instance-game-settings/1.0.0"
            | "https://schemas.glavo.site/hmcl/instance-game-settings/1.0.1"
    ) || !overrides.contains(&"runningDirectory")
        || !cfg.running_directory.is_empty()
    {
        return None;
    }
    Some(Settings {
        format: "HMCL",
        memory: cfg.max_memory.filter(|_| {
            overrides.contains(&"autoMemory")
                && overrides.contains(&"maxMemory")
                && cfg.auto_memory == Some(false)
        }),
    })
}

fn modpack(text: &str) -> Option<Settings> {
    #[derive(Deserialize)]
    struct Manifest {
        name: String,
    }
    #[derive(Deserialize)]
    struct Pack<'a> {
        #[serde(rename = "type")]
        kind: &'a str,
        name: String,
        manifest: Manifest,
        #[serde(rename = "overrides")]
        _overrides: Vec<serde::de::IgnoredAny>,
    }
    let cfg: Pack = object(text)?;
    (matches!(
        cfg.kind,
        "HMCL" | "Curse" | "Modrinth" | "MultiMC" | "Mcbbs" | "Server"
    ) && !cfg.name.trim().is_empty()
        && cfg.manifest.name == cfg.name)
        .then_some(Settings {
            format: "HMCL",
            memory: None,
        })
}

fn pcl_settings(text: &str) -> Option<Settings> {
    let (mut v2, mut legacy, mut ram, mut slider) = (None, None, None, None);
    for line in text.trim_start_matches('\u{feff}').split(['\r', '\n']) {
        if line.is_empty() {
            continue;
        }
        let (key, value) = line.split_once(':')?;
        let field = match key {
            "VersionArgumentIndieV2" => &mut v2,
            "VersionArgumentIndie" => &mut legacy,
            "VersionRamType" => &mut ram,
            "VersionRamCustom" => &mut slider,
            _ => continue,
        };
        if field.replace(value).is_some() {
            return None;
        }
    }
    // McInstance.PathIndie only migrates the old integer if V2 was never saved.
    if !v2.map_or(legacy == Some("1"), |v| v.eq_ignore_ascii_case("true")) {
        return None;
    }
    let memory = slider.filter(|_| ram == Some("1")).and_then(|value| {
        // PageInstanceSetup.GetRam stores a nonlinear slider index, not MiB.
        let n: u32 = value.parse().ok()?;
        Some(match n {
            7..=12 => (n + 3) * 1024 / 10,
            13..=25 => (n - 9) * 512,
            26..=33 => (n - 17) * 1024,
            34..=41 => (n - 25) * 2048,
            _ => return None,
        })
    });
    Some(Settings {
        format: "PCL",
        memory,
    })
}
