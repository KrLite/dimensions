use super::change;
use crate::{java, manifest, migration, preferences};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JavaSettings {
    pub path: String,
    pub args: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchSettings {
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    pub min_memory_mb: u32,
}

impl Default for LaunchSettings {
    fn default() -> Self {
        Self {
            width: 960,
            height: 540,
            fullscreen: false,
            min_memory_mb: 256,
        }
    }
}

impl LaunchSettings {
    pub(crate) fn validate(self, memory_mb: u32) -> Result<(), String> {
        if !(320..=16384).contains(&self.width) || !(240..=16384).contains(&self.height) {
            return Err("Choose a game resolution between 320×240 and 16384×16384".into());
        }
        if !(128..=memory_mb).contains(&self.min_memory_mb) {
            return Err(format!("Initial memory must be 128–{memory_mb} MB"));
        }
        Ok(())
    }
}

pub fn save_launch(root: &Path, id: &str, settings: LaunchSettings) -> Result<(), String> {
    change(&root.join("instances"), id, |record| {
        let row = &mut record.instance;
        if row.archived || migration::development(root, row)?.is_some() {
            return Err("Select an active, non-development instance".into());
        }
        settings.validate(row.memory_mb)?;
        row.launch = settings;
        Ok(())
    })?;
    Ok(())
}

impl JavaSettings {
    pub(super) fn inherited(&self) -> bool {
        self.path.is_empty() && self.args.is_empty()
    }

    pub(super) fn validate(&self, major: u32) -> Result<(), String> {
        if self.args.len() > 128 || self.args.iter().map(|s| s.len() + 1).sum::<usize>() > 8192 {
            return Err("Too many JVM arguments (128 arguments or 8 KiB maximum)".into());
        }
        for (i, arg) in self.args.iter().enumerate() {
            if arg.chars().any(char::is_control) || !allowed(arg, major) {
                return Err(format!(
                    "Unsupported or launcher-managed JVM argument #{} for Java {major}. Remove it or create a separate copy.",
                    i + 1
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn configured(
        &self,
        major: u32,
        global: &preferences::Preferences,
    ) -> Result<Option<PathBuf>, String> {
        self.validate(major)?;
        let path = if !self.path.is_empty() {
            &self.path
        } else {
            let Some(entry) = global
                .java_runtimes
                .iter()
                .find(|entry| entry.major == major)
            else {
                return Ok(None);
            };
            &entry.path
        };
        if path.is_empty() {
            return Ok(None);
        }
        java::configured(Path::new(path), major).map(Some)
    }
}

// Arguments are individual argv entries, never a shell command. Permit tuning,
// not another entry point, launcher paths, agents, or VM command/file hooks.
fn allowed(arg: &str, major: u32) -> bool {
    if let Some(property) = arg.strip_prefix("-D") {
        let key = property.split_once('=').map_or(property, |(key, _)| key);
        return !key.is_empty()
            && key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            && ![
                "java.",
                "jdk.",
                "sun.",
                "user.",
                "os.",
                "org.lwjgl.",
                "fabric.",
                "quilt.",
                "fml.",
                "log4j",
                "libraryDirectory",
                "FabricMcEmu",
            ]
            .iter()
            .any(|prefix| key.starts_with(prefix));
    }
    if let Some(size) = arg.strip_prefix("-Xss") {
        return quantity(size);
    }
    if let Some(flag) = arg.strip_prefix("-XX:") {
        if let Some(toggle) = flag.strip_prefix(['+', '-']) {
            match toggle {
                "UseZGC" | "UseShenandoahGC" => return major >= 17,
                "ZGenerational" => return major == 21,
                _ => (),
            }
            return matches!(
                toggle,
                "UseG1GC"
                    | "UseParallelGC"
                    | "UseSerialGC"
                    | "UseStringDeduplication"
                    | "AlwaysPreTouch"
                    | "ParallelRefProcEnabled"
                    | "DisableExplicitGC"
                    | "UseNUMA"
                    | "UseLargePages"
                    | "UnlockExperimentalVMOptions"
                    | "PerfDisableSharedMem"
                    | "UseCompressedOops"
            );
        }
        return flag.split_once('=').is_some_and(|(key, value)| {
            matches!(
                key,
                "MaxGCPauseMillis"
                    | "G1HeapRegionSize"
                    | "G1ReservePercent"
                    | "G1NewSizePercent"
                    | "G1MaxNewSizePercent"
                    | "G1MixedGCCountTarget"
                    | "G1MixedGCLiveThresholdPercent"
                    | "G1HeapWastePercent"
                    | "G1RSetUpdatingPauseTimePercent"
                    | "InitiatingHeapOccupancyPercent"
                    | "SurvivorRatio"
                    | "MaxTenuringThreshold"
                    | "ParallelGCThreads"
                    | "ConcGCThreads"
                    | "ActiveProcessorCount"
                    | "ReservedCodeCacheSize"
                    | "MaxDirectMemorySize"
                    | "MaxMetaspaceSize"
            ) && quantity(value)
        });
    }
    matches!(
        arg,
        "-ea" | "-esa" | "-da" | "-dsa" | "-server" | "-Xint" | "-Xmixed" | "-Xbatch"
    )
}

fn quantity(value: &str) -> bool {
    let n = value
        .strip_suffix(['k', 'K', 'm', 'M', 'g', 'G'])
        .unwrap_or(value);
    !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())
}

pub fn save_java(root: &Path, id: &str, settings: JavaSettings) -> Result<(), String> {
    change(&root.join("instances"), id, |record| {
        let row = &mut record.instance;
        if row.archived || migration::development(root, row)?.is_some() {
            return Err("Select an active, non-development instance".into());
        }
        let major = manifest::java_major(&row.version).ok_or("Unsupported Minecraft version")?;
        settings.validate(major)?;
        if !settings.path.is_empty() {
            java::configured(Path::new(&settings.path), major)?;
        }
        row.java = settings;
        Ok(())
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{library, runtime};

    #[test]
    fn version_specific_gc_flags_cannot_break_the_target_runtime() {
        let mut java = JavaSettings {
            path: String::new(),
            args: vec!["-XX:+UseZGC".into()],
        };
        assert!(java.validate(8).is_err());
        assert!(java.validate(17).is_ok());
        java.args.push("-XX:+ZGenerational".into());
        assert!(java.validate(17).is_err());
        assert!(java.validate(21).is_ok());
        assert!(java.validate(25).is_err());
    }

    #[test]
    fn override_is_atomic_and_snapshotted_by_copies_and_development_players() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = root.join("instances");
        let row =
            library::create(&dir, "Game".into(), "26.3".into(), library::Loader::Vanilla).unwrap();
        let settings = JavaSettings {
            path: String::new(),
            args: vec!["-XX:+UseG1GC".into(), "-Dmod.name=a b".into()],
        };
        save_java(root, &row.id, settings.clone()).unwrap();
        let copy = library::duplicate(&dir, &row.id, "Copy".into()).unwrap();
        let full = migration::duplicate(root, &row.id, "Full".into()).unwrap();
        let players = migration::develop(root, &row.id, 2, 2048, None).unwrap();
        assert!(save_java(root, &players[0].id, JavaSettings::default()).is_err());
        for arg in [
            "-cp",
            "-jar",
            "Main",
            "@args",
            "-Xmx4g",
            "-Duser.home=elsewhere",
            "-Djava.system.class.loader=Other",
            "-javaagent:a.jar",
            "-XX:OnError=cmd",
            "-XX:MaxHeapSize=1",
            "-Dfoo=\n",
            "-XX:Flags=file",
        ] {
            let bad = JavaSettings {
                args: vec![arg.into()],
                ..Default::default()
            };
            assert!(save_java(root, &row.id, bad).is_err(), "{arg}");
        }
        assert!(
            save_java(
                root,
                &row.id,
                JavaSettings {
                    path: "not-a-java-home".into(),
                    args: vec![]
                }
            )
            .is_err()
        );
        assert_eq!(runtime::instance(root, &row.id).unwrap().java, settings);
        save_java(root, &row.id, JavaSettings::default()).unwrap();
        assert_eq!(
            runtime::instance(root, &row.id).unwrap().java,
            JavaSettings::default()
        );
        for item in players.iter().chain([&copy, &full]) {
            assert_eq!(runtime::instance(root, &item.id).unwrap().java, settings);
        }
    }

    #[test]
    fn explicit_paths_never_silently_fall_back_or_apply_to_unrelated_majors() {
        let global = preferences::Preferences {
            java_runtimes: vec![preferences::JavaRuntimeSetting {
                major: 25,
                path: "missing".into(),
            }],
            ..Default::default()
        };
        let mut settings = JavaSettings::default();
        assert!(settings.configured(25, &global).is_err());
        for major in [8, 17, 21] {
            assert_eq!(settings.configured(major, &global).unwrap(), None);
        }
        settings.path = "missing".into();
        assert!(settings.configured(21, &global).is_err());
    }
}
