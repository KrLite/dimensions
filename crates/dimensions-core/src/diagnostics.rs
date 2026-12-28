// In diagnostic priority order, from specific causes to loader summaries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Failure {
    Disk,
    Java,
    Reservation,
    Memory,
    ShutdownWatchdog,
    ShutdownDescription,
    Graphics,
    Mixin,
    Mods,
    ModLoad,
    ModSummary,
    Other,
}

fn failure(line: &str) -> Option<Failure> {
    let has = |patterns: &[&str]| patterns.iter().any(|pattern| line.contains(pattern));
    if has(&[
        "No space left on device",
        "There is not enough space on the disk",
        "Disk quota exceeded",
        "ENOSPC",
    ]) {
        Some(Failure::Disk)
    } else if has(&[
        "UnsupportedClassVersionError",
        "Unsupported class file major version",
        "Unsupported Java version",
        "compiled by a more recent version of the Java Runtime",
        "(java), but only the wrong version is present",
    ]) {
        Some(Failure::Java)
    } else if line.contains("Could not reserve enough space for object heap") {
        Some(Failure::Reservation)
    } else if has(&["OutOfMemoryError", "Out of memory!", "Java heap space"]) {
        Some(Failure::Memory)
    } else if line
        .contains("java.lang.Error: Watchdog (Client shutdown from window close callback)")
    {
        Some(Failure::ShutdownWatchdog)
    } else if line.contains("Description: Client shutdown from window close callback") {
        Some(Failure::ShutdownDescription)
    } else if has(&[
        "GLFW error",
        "Failed to initialize GLFW",
        "Failed to find a suitable pixel format",
        "does not appear to support OpenGL",
    ]) {
        Some(Failure::Graphics)
    } else if has(&["MixinApplyError:", "Critical injection failure:"])
        || (line.contains("Mixin [") && line.contains("FAILED during APPLY"))
        || (line.contains("Mixin apply for mod ") && line.contains(" failed "))
        || (line.contains("Mixin transformation of ") && line.contains(" failed"))
    {
        Some(Failure::Mixin)
    } else if has(&[
        "Incompatible mods",
        "Incompatible mod set",
        "Mod resolution failed",
        "ModResolutionException",
        "Missing or unsupported mandatory dependencies",
        "DuplicateModsFoundException",
    ]) {
        Some(Failure::Mods)
    } else if has(&[
        "Could not execute entrypoint stage ",
        "Failed to create mod instance.",
        "has failed to load correctly",
    ]) {
        Some(Failure::ModLoad)
    } else if line.contains("ModLoadingException:") {
        Some(Failure::ModSummary)
    } else {
        None
    }
}

/// Diagnose known failures. A Realms 401 can occur during normal play.
pub fn diagnose(log: &str) -> Option<&'static str> {
    analyze(log).1.advice()
}

impl Failure {
    pub(crate) fn code(self) -> Option<&'static str> {
        Some(match self {
            Self::Disk => "disk_full",
            Self::Java => "java_incompatible",
            Self::Reservation => "memory_reservation",
            Self::Memory => "out_of_memory",
            Self::ShutdownWatchdog | Self::ShutdownDescription => "shutdown_stall",
            Self::Graphics => "graphics",
            Self::Mixin => "mixin",
            Self::Mods => "mod_conflict",
            Self::ModLoad | Self::ModSummary => "mod_load",
            Self::Other => return None,
        })
    }

    pub(crate) fn advice(self) -> Option<&'static str> {
        Some(match self {
            Failure::Disk => {
                "Not enough disk space. Free up space on the game drive and try again."
            }
            Failure::Java => {
                "Incompatible Java version. Use the Java version required by Minecraft and its mods."
            }
            Failure::Reservation => {
                "Java could not reserve memory. Lower the instance memory limit and close other apps."
            }
            Failure::Memory => {
                "Minecraft ran out of memory. Raise the instance memory limit or disable heavy mods."
            }
            Failure::ShutdownWatchdog | Failure::ShutdownDescription => {
                "Minecraft stalled during shutdown. Use Save and Quit to Title Screen, wait for the title screen, then choose Quit Game instead of closing the window."
            }
            Failure::Graphics => {
                "OpenGL startup failed. Update your graphics driver or use a compatible GPU."
            }
            Failure::Mixin => {
                "A mod could not apply a mixin. Check that the named mod supports this Minecraft version and your other mods."
            }
            Failure::Mods => {
                "Mod conflict. Install the required dependencies or remove incompatible mods."
            }
            Failure::ModLoad | Failure::ModSummary => {
                "A mod failed to load. Update or disable the mod named in the error."
            }
            Failure::Other => return None,
        })
    }
}

#[cfg(test)]
fn locate(log: &str) -> Option<usize> {
    analyze(log).0
}

fn hook_trace(line: &str, first: bool) -> bool {
    let line = line.trim_start();
    if first {
        let class = line.split([':', ' ']).next().unwrap_or_default();
        if class.ends_with("Error") || class.ends_with("Exception") {
            return true;
        }
    }
    line.starts_with("at ")
        || line.starts_with("Caused by:")
        || line.starts_with("Suppressed:")
        || line.starts_with("... ")
}

/// Select the culprit line and failure together, before redaction.
pub(crate) fn analyze(log: &str) -> (Option<usize>, Failure) {
    let mut hook_header = None;
    let mut best = None;
    let mut requirement = None;
    let mut cause = None;
    let mut exception = None;
    for (index, line) in log.lines().enumerate() {
        // Mod Menu catches failures in optional config screens, even when logged at ERROR.
        // Skip only that throwable, not a later failure involving the same classes.
        if (line.contains("broken implementation")
            && (line.contains("ModMenu") || line.contains("Mod Menu")))
            || (line.contains("WARN") && line.contains("Mixin apply for mod "))
        {
            hook_header = Some(!line.contains("Error:") && !line.contains("Exception:"));
            continue;
        }
        if let Some(first) = hook_header {
            if hook_trace(line, first) {
                hook_header = Some(false);
                continue;
            }
            hook_header = None;
        }
        let nested = line.contains("Caused by:");
        if let Some(kind) = failure(line)
            && best.is_none_or(|(previous, _)| kind < previous || (nested && kind == previous))
        {
            best = Some((kind, index));
        }
        if line.contains(" requires ") && (line.contains("Mod ") || line.contains("mod '")) {
            requirement.get_or_insert(index);
        }
        if nested {
            cause = Some(index);
        } else if line.contains("Exception in thread ")
            || line.contains("Exception:")
            || line.ends_with("Exception")
            || line.contains("Error:")
        {
            exception.get_or_insert(index);
        }
    }
    match best {
        Some((Failure::Mods, index)) => (Some(requirement.unwrap_or(index)), Failure::Mods),
        Some((kind, index)) => (Some(index), kind),
        None => (requirement.or(cause).or(exception), Failure::Other),
    }
}

fn contains_address(line: &str) -> bool {
    use std::net::{Ipv4Addr, Ipv6Addr};

    // Ports, Java's hostname/address notation and IPv6 zone IDs aren't part of the IP.
    if line.contains('.')
        && line
            .split(|c: char| !c.is_ascii_digit() && c != '.')
            .any(|s| s.len() >= 7 && s.trim_matches('.').parse::<Ipv4Addr>().is_ok())
    {
        return true;
    }
    line.contains(':')
        && line
            .split(|c: char| !c.is_ascii_hexdigit() && c != ':')
            .any(|s| {
                s.contains(':')
                    && (s.parse::<Ipv6Addr>().is_ok()
                        || s.trim_matches(':').parse::<Ipv6Addr>().is_ok())
            })
}

fn contains_private_data(lower: &str) -> bool {
    if [
        "token",
        "authorization",
        "bearer",
        "xbl3.0",
        "eyj",
        "session id",
        "sessionid",
        "session_id",
        "--session",
        "--user",
        "--uuid",
        "--xuid",
        "--clientid",
        "--client-id",
        "--client_id",
        "--proxyuser",
        "--profileproperties",
        "--account",
        "--email",
        "password",
        "username",
        "setting user:",
        "-duser.name=",
        "/users/",
        "/home/",
        "/root/",
        r"\users\",
        r"\documents and settings\",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
    {
        return true;
    }

    // Accept both dashed UUIDs and the compact profile IDs used by Minecraft.
    let mut hex = 0;
    for byte in lower.bytes() {
        if byte.is_ascii_hexdigit() {
            hex += 1;
            if hex == 32 {
                return true;
            }
        } else if byte != b'-' {
            hex = 0;
        }
    }
    lower
        .match_indices('@')
        .any(|(i, _)| i > 0 && !lower[..i].ends_with(char::is_whitespace))
        || contains_address(lower)
}

/// Mask whole records: quoted arguments, paths and credentials can span multiple
/// words. Keep the exact line endings so locations still refer to the original log.
pub fn redact(log: &str) -> String {
    let mut report = String::with_capacity(log.len());
    let mut lower = String::new();
    for record in log.split_inclusive('\n') {
        let line = record.trim_end_matches(['\r', '\n']);
        lower.clear();
        lower.push_str(line);
        lower.make_ascii_lowercase();
        if contains_private_data(&lower) {
            report.push_str("[redacted]");
            report.push_str(&record[line.len()..]);
        } else {
            report.push_str(record);
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_incidental_messages() {
        assert_eq!(diagnose(""), None);
        assert_eq!(analyze(""), (None, Failure::Other));
        assert_eq!(diagnose("Realms service error (401)"), None);
        assert_eq!(diagnose("[INFO] Backend library: LWJGL"), None);
    }

    const OPTIONAL_SCREEN: &str = "[Render thread/ERROR]: Mod appleskin provides a broken implementation of ModMenuApi\r\n\
        java.lang.NoClassDefFoundError: me/shedaniel/clothconfig2/api/ConfigBuilder\r\n\
        \tat squeek.appleskin.ModMenuIntegration.getModConfigScreenFactory(ModMenuIntegration.java:20)\r\n\
        Caused by: java.lang.ClassNotFoundException: me.shedaniel.clothconfig2.api.ConfigBuilder\r\n\
        \t... 12 more\r\n";

    #[test]
    fn optional_config_screen_is_not_a_launch_failure() {
        let log = format!("{OPTIONAL_SCREEN}[Render thread/INFO]: Loaded 42 advancements");
        assert_eq!(diagnose(&log), None);
        assert_eq!(locate(&log), None);

        let log = format!("{OPTIONAL_SCREEN}java.lang.IllegalStateException: ticking entity");
        assert_eq!(diagnose(&log), None);
        assert_eq!(locate(&log), Some(5));
    }

    #[test]
    fn optional_trace_cannot_supply_advice_or_mask_a_real_mod_failure() {
        let log = format!(
            "{OPTIONAL_SCREEN}Caused by: java.lang.UnsupportedClassVersionError: config screen\n\
             [Render thread/INFO]: Joining world\n\
             java.lang.RuntimeException: Could not execute entrypoint stage 'client' due to errors, provided by 'appleskin'!\n\
             Caused by: java.lang.NoClassDefFoundError: me/shedaniel/clothconfig2/api/ConfigBuilder"
        );
        assert!(diagnose(&log).unwrap().contains("mod failed to load"));
        assert_eq!(locate(&log), Some(7));
    }

    #[test]
    fn inline_hook_error_does_not_swallow_the_next_throwable() {
        let log = "[WARN] Mod appleskin provides a broken implementation of ModMenuApi: java.lang.NoClassDefFoundError: ConfigBuilder\n\
                   java.lang.IllegalStateException: ticking entity";
        assert_eq!(locate(log), Some(1));
    }

    #[test]
    fn named_mod_beats_loader_summary() {
        let log = "net.neoforged.fml.ModLoadingException: Loading errors encountered:\n\
                   - Example (example) has failed to load correctly";
        assert!(diagnose(log).unwrap().contains("mod failed to load"));
        assert_eq!(locate(log), Some(1));
    }

    #[test]
    fn optional_mixin_warning_does_not_mask_a_later_crash() {
        let log = "[main/WARN]: Mixin apply for mod example failed optional.json:Example\n\
                   org.spongepowered.asm.mixin.transformer.throwables.InvalidMixinException: missing target\n\
                   Caused by: java.lang.ClassNotFoundException: optional.Target\n\
                   [Render thread/INFO]: Joining world\n\
                   java.lang.IllegalStateException: ticking entity";
        assert_eq!(diagnose(log), None);
        assert_eq!(locate(log), Some(4));
    }

    #[test]
    fn mixin_failure_beats_entrypoint_wrapper_but_not_a_specific_system_cause() {
        let log = "java.lang.RuntimeException: Could not execute entrypoint stage 'main' due to errors\n\
                   Caused by: org.spongepowered.asm.mixin.throwables.MixinApplyError: Mixin [example.mixins.json:ClientMixin] FAILED during APPLY\n\
                   Caused by: org.spongepowered.asm.mixin.injection.throwables.InjectionError: Critical injection failure: target not found";
        assert!(diagnose(log).unwrap().contains("mixin"));
        assert_eq!(locate(log), Some(2));
        let log = format!("{log}\nCaused by: java.lang.OutOfMemoryError: Java heap space");
        assert!(diagnose(&log).unwrap().contains("memory"));
        assert_eq!(locate(&log), Some(3));
    }

    #[test]
    fn shutdown_watchdog_takes_precedence_over_realms_and_crash_description() {
        let description = "Description: Client shutdown from window close callback";
        let watchdog = "java.lang.Error: Watchdog (Client shutdown from window close callback)";
        let log = format!(
            "RealmsServiceException: Realms service error (401)\nSaving world\n{description}\n\n{watchdog}"
        );
        let advice = diagnose(&log).unwrap();
        assert!(advice.contains("shutdown"));
        assert!(advice.contains("Quit Game"));
        assert_eq!(locate(&log), Some(4));
        assert_eq!(diagnose(description), Some(advice));
        assert_eq!(diagnose(watchdog), Some(advice));
        assert_eq!(
            diagnose("java.lang.Error: Watchdog (Server tick loop)"),
            None
        );
    }

    #[test]
    fn distinguishes_java_requirements_from_mod_dependencies() {
        let mods = "Incompatible mods found!\nMod 'Example' requires version 2 of 'Library'";
        assert!(diagnose(mods).unwrap().starts_with("Mod conflict"));
        assert_eq!(locate(mods), Some(1));
        let java = "Incompatible mods found!\nMod 'Example' requires version 21 or later of \
                    'OpenJDK' (java), but only the wrong version is present: 17!";
        assert!(diagnose(java).unwrap().starts_with("Incompatible Java"));
        assert_eq!(locate(java), Some(1));
    }

    #[test]
    fn locates_the_diagnosed_failure_before_secondary_errors() {
        let log = "Incompatible mods found!\r\n\r\nMod 'A' requires 'B'\r\n\
                   Caused by: java.lang.OutOfMemoryError\r\n\
                   Caused by: java.io.IOException: No space left on device\r\n\
                   UnsupportedClassVersionError";
        let (line, failure) = analyze(log);
        assert_eq!((line, failure), (Some(4), Failure::Disk));
        assert!(
            failure
                .advice()
                .unwrap()
                .starts_with("Not enough disk space")
        );
        assert_eq!(locate("GLFW error\nIncompatible mods"), Some(0));
        assert_eq!(locate("Realms service error (401)\n[INFO] LWJGL"), None);
        assert_eq!(locate(""), None);
    }

    #[test]
    fn locates_underlying_exceptions_even_without_advice() {
        let log = "Exception in thread \"main\" java.lang.RuntimeException\n\
                   Caused by: java.lang.IllegalStateException\n\
                   Caused by: example.BadConfigException: missing file\n\
                   \tat example.Main.run(Main.java:42)";
        assert_eq!(diagnose(log), None);
        assert_eq!(locate(log), Some(2));
        let repeated = "OutOfMemoryError\nCaused by: java.lang.OutOfMemoryError: Java heap space";
        assert_eq!(locate(repeated), Some(1));
        assert_eq!(locate("Starting\njava.lang.NullPointerException"), Some(1));
    }

    #[test]
    fn report_masks_credentials_and_account_arguments() {
        for record in [
            "AccessToken: secret",
            r#"{"refresh_token":"secret"}"#,
            "Authorization: Basic secret",
            "bEaReR secret",
            "XBL3.0 x=123;secret",
            "eyJhbGciOiJSUzI1NiJ9.payload.signature",
            "Session ID is secret",
            "Setting user: Player",
            "--username=Player",
            "[--uuid, player-id]",
            "--xuid 12345",
            "--clientId=12345",
            r#"--userProperties "private data""#,
        ] {
            assert_eq!(redact(record), "[redacted]", "{record}");
        }
    }

    #[test]
    fn report_masks_identifiers_paths_and_addresses() {
        for record in [
            "file:/Users/Jane Doe/Library/game",
            "/home/山田/.minecraft",
            r"C:\Users\Jane Doe\AppData\Roaming",
            "D:/USERS/Jane/game",
            "<jane+test@example.org>",
            "id=12345678-9abc-def0-1234-56789ABCDEF0",
            "profile: 123456789abcdef0123456789abcdef0",
            "Connected to example.org/192.0.2.1:25565",
            "Connecting to [2001:db8::1]:25565",
            "ip:2001:db8::1234",
            "remote /fe80::1234%en0",
        ] {
            assert_eq!(redact(record), "[redacted]", "{record}");
        }
    }

    #[test]
    fn report_preserves_line_numbers_endings_and_safe_text() {
        let log =
            "[12:34:56] Minecraft 1.21.4\r\n--username Alice\r\n\nGLFW error\nsecret@example.org";
        let report = redact(log);
        assert_eq!(
            report,
            "[12:34:56] Minecraft 1.21.4\r\n[redacted]\r\n\nGLFW error\n[redacted]"
        );
        assert_eq!(locate(&report), Some(3));
        assert_eq!(redact("--username Alice\n"), "[redacted]\n");
        assert_eq!(redact(""), "");
    }

    #[test]
    fn heap_reservation_failure_calls_for_less_memory() {
        let log = "Could not reserve enough space for object heap";
        let advice = diagnose(log).unwrap();
        assert!(advice.contains("Lower the instance memory limit"));
    }

    #[test]
    fn realms_errors_do_not_mask_launch_failures() {
        for (failure, advice) in [
            (
                "GLFW error 65545: NSGL: Failed to find a suitable pixel format",
                "Update your graphics driver",
            ),
            (
                "java.lang.OutOfMemoryError: Java heap space",
                "Raise the instance memory limit",
            ),
            (
                "Incompatible mods found!",
                "Install the required dependencies",
            ),
            (
                "java.lang.UnsupportedClassVersionError: Main",
                "Use the Java version",
            ),
            (
                "java.io.IOException: No space left on device",
                "Free up space",
            ),
        ] {
            let log = format!("Realms 401\n{failure}\nRealms 401");
            assert!(diagnose(&log).unwrap().contains(advice), "{failure}");
        }
    }
}
