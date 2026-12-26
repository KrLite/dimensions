/// Only diagnose launch failures. A Realms 401 can occur during normal play.
pub fn diagnose(log: &str) -> Option<&'static str> {
    let has = |patterns: &[&str]| patterns.iter().any(|pattern| log.contains(pattern));

    // Check specific causes before loader summaries such as "Incompatible mods".
    if has(&[
        "No space left on device",
        "There is not enough space on the disk",
        "Disk quota exceeded",
        "ENOSPC",
    ]) {
        Some("Not enough disk space. Free up space on the game drive and try again.")
    } else if has(&[
        "UnsupportedClassVersionError",
        "Unsupported class file major version",
        "Unsupported Java version",
        "compiled by a more recent version of the Java Runtime",
        "(java), but only the wrong version is present",
    ]) {
        Some("Incompatible Java version. Use the Java version required by Minecraft and its mods.")
    } else if log.contains("Could not reserve enough space for object heap") {
        Some("Java could not reserve memory. Lower the instance memory limit and close other apps.")
    } else if has(&["OutOfMemoryError", "Out of memory!", "Java heap space"]) {
        Some("Minecraft ran out of memory. Raise the instance memory limit or disable heavy mods.")
    } else if has(&[
        "GLFW error",
        "Failed to initialize GLFW",
        "Failed to find a suitable pixel format",
        "does not appear to support OpenGL",
    ]) {
        Some("OpenGL startup failed. Update your graphics driver or use a compatible GPU.")
    } else if has(&[
        "Incompatible mods",
        "Incompatible mod set",
        "Mod resolution failed",
        "ModResolutionException",
        "Missing or unsupported mandatory dependencies",
        "DuplicateModsFoundException",
    ]) {
        Some("Mod conflict. Install the required dependencies or remove incompatible mods.")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_incidental_messages() {
        assert_eq!(diagnose(""), None);
        assert_eq!(diagnose("Realms service error (401)"), None);
        assert_eq!(diagnose("[INFO] Backend library: LWJGL"), None);
    }

    #[test]
    fn distinguishes_java_requirements_from_mod_dependencies() {
        let mods = "Incompatible mods found!\nMod 'Example' requires version 2 of 'Library'";
        assert!(diagnose(mods).unwrap().starts_with("Mod conflict"));
        let java = "Incompatible mods found!\nMod 'Example' requires version 21 or later of \
                    'OpenJDK' (java), but only the wrong version is present: 17!";
        assert!(diagnose(java).unwrap().starts_with("Incompatible Java"));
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
