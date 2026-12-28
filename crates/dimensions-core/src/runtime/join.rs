use std::net::{Ipv4Addr, Ipv6Addr};

pub(super) fn valid(server: &str) -> bool {
    if let Some(address) = server.strip_prefix('[') {
        let Some((host, suffix)) = address.split_once(']') else {
            return false;
        };
        return host.parse::<Ipv6Addr>().is_ok()
            && (suffix.is_empty() || suffix.strip_prefix(':').is_some_and(valid_port));
    }

    let host = match server.split_once(':') {
        Some((host, port)) if valid_port(port) => host,
        Some(_) => return false,
        None => server,
    };
    if host.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return host.parse::<Ipv4Addr>().is_ok();
    }
    host.len() <= 253
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

pub(super) fn arguments(cmd: &mut std::process::Command, version: &str, server: &str) {
    // Quick Play replaced --server/--port in 1.20. The address was validated
    // before preparation, including brackets around IPv6 literals.
    if version
        .strip_prefix("1.")
        .and_then(|v| v.split('.').next()?.parse::<u32>().ok())
        .is_some_and(|minor| minor < 20)
    {
        let (host, port) = server
            .rsplit_once(':')
            .filter(|(_, port)| !port.contains(']'))
            .unwrap_or((server, "25565"));
        cmd.args(["--server", host, "--port", port]);
    } else {
        cmd.args(["--quickPlayMultiplayer", server]);
    }
}

fn valid_port(port: &str) -> bool {
    port.len() <= 5
        && port.bytes().all(|b| b.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|n| n != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_hosts_and_literal_addresses_with_optional_ports() {
        for server in [
            "localhost",
            "Play-2.example.org:25565",
            "192.0.2.1",
            "127.0.0.1:1",
            "[::1]",
            "[2001:db8::1]:65535",
        ] {
            assert!(valid(server), "{server:?}");
        }
        let label = "a".repeat(63);
        let host = format!("{label}.{label}.{label}.{}", "b".repeat(61));
        assert!(valid(&format!("{host}:25565")));
        assert!(!valid(&format!("{host}b")));
        assert!(!valid(&format!("{label}a.org")));
    }

    #[test]
    fn legacy_join_keeps_literals_and_separates_ports() {
        for (address, host, port) in [
            ("localhost", "localhost", "25565"),
            ("[::1]", "[::1]", "25565"),
            ("[::1]:20000", "[::1]", "20000"),
        ] {
            let mut cmd = std::process::Command::new("java");
            arguments(&mut cmd, "1.16.5", address);
            assert!(cmd.get_args().eq(["--server", host, "--port", port]));
            let mut modern = std::process::Command::new("java");
            arguments(&mut modern, "1.20.1", address);
            assert!(modern.get_args().eq(["--quickPlayMultiplayer", address]));
        }
    }

    #[test]
    fn rejects_non_addresses_and_malformed_hosts_or_ports() {
        for server in [
            "",
            ":25565",
            "localhost:000001",
            "https://example.org",
            "host/path",
            "host\\path",
            "host?query",
            "host#fragment",
            "user@host",
            " host",
            "host ",
            "ho\nst",
            "host\0",
            "--demo",
            "a..b",
            ".host",
            "host.",
            "a-.b",
            "a_b",
            "256.0.0.1",
            "127.1",
            "::1",
            "[host]",
            "[127.0.0.1]",
            "[::1",
            "[::1]x",
            "[::1]:",
            "[::1]:65536",
            "host:",
            "host:0",
            "host:-1",
            "host:+1",
            "host:65536",
            "host:abc",
            "host:1:2",
        ] {
            assert!(!valid(server), "{server:?}");
        }
    }
}
