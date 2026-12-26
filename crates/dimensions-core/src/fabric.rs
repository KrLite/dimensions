use crate::download::Artifact;

const MAVEN: &str = "https://maven.fabricmc.net";

fn jar(path: &str, size: u64, sha1: &str) -> Artifact {
    Artifact {
        path: format!("libraries/{path}").into(),
        url: format!("{MAVEN}/{path}"),
        size,
        sha1: sha1.into(),
    }
}

pub fn libraries(version: &str) -> Result<Vec<Artifact>, String> {
    // Unobfuscated 26.x releases share Fabric's empty mappings JAR but keep versioned cache paths.
    let (source, size, sha1) = match version {
        "26.4.1" | "26.3" => ("0.0.0", 572, "29daec33f16264c910f74a926406bae5cf36d81e"),
        "1.21.11" => (version, 797_685, "f1e2033afc8b637150c223b2bfd352d37544bc96"),
        _ => return Err(format!("Unsupported Minecraft version: {version}")),
    };
    Ok(vec![
        jar(
            "org/ow2/asm/asm/9.10.1/asm-9.10.1.jar",
            126_151,
            "ada2141c0cc52ee8f5c48cd5fa4ce0e794f22236",
        ),
        jar(
            "org/ow2/asm/asm-analysis/9.10.1/asm-analysis-9.10.1.jar",
            35_140,
            "8d49f14d51f632cb1d87c88d1ceaf50db0d8af1b",
        ),
        jar(
            "org/ow2/asm/asm-commons/9.10.1/asm-commons-9.10.1.jar",
            74_840,
            "4229e4c55fd8e01c23f9fe9884075cc628aacc50",
        ),
        jar(
            "org/ow2/asm/asm-tree/9.10.1/asm-tree-9.10.1.jar",
            51_958,
            "e244332a17564c1d1572449399a842de35881be2",
        ),
        jar(
            "org/ow2/asm/asm-util/9.10.1/asm-util-9.10.1.jar",
            95_628,
            "7bb9d450e8d4cbf9f9e04096c44bbfe7fba80b15",
        ),
        jar(
            "net/fabricmc/sponge-mixin/0.17.5+mixin.0.8.7/sponge-mixin-0.17.5+mixin.0.8.7.jar",
            1_551_593,
            "0cef8519a91129d0c21fa03bb9378f0e8ca810e5",
        ),
        jar(
            "net/fabricmc/fabric-loader/0.20.1/fabric-loader-0.20.1.jar",
            1_988_880,
            "7c7f9831e9f27b303d5d08decb5f4258a9f03296",
        ),
        Artifact {
            path: format!(
                "libraries/net/fabricmc/intermediary/{version}/intermediary-{version}.jar"
            )
            .into(),
            url: format!("{MAVEN}/net/fabricmc/intermediary/{source}/intermediary-{source}.jar"),
            size,
            sha1: sha1.into(),
        },
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn loader_classpath_includes_obfuscated_client_mappings() {
        let files = libraries("1.21.11").unwrap();
        let names: Vec<_> = files
            .iter()
            .map(|file| file.path.file_name().unwrap().to_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "asm-9.10.1.jar",
                "asm-analysis-9.10.1.jar",
                "asm-commons-9.10.1.jar",
                "asm-tree-9.10.1.jar",
                "asm-util-9.10.1.jar",
                "sponge-mixin-0.17.5+mixin.0.8.7.jar",
                "fabric-loader-0.20.1.jar",
                "intermediary-1.21.11.jar",
            ]
        );
        for file in &files {
            let path = file.path.strip_prefix("libraries").unwrap();
            assert_eq!(
                file.url,
                format!("https://maven.fabricmc.net/{}", path.display())
            );
        }
        let mappings = files.last().unwrap();
        assert_eq!(mappings.size, 797_685);
        assert_eq!(mappings.sha1, "f1e2033afc8b637150c223b2bfd352d37544bc96");
    }

    #[test]
    fn unobfuscated_clients_use_shared_source_and_separate_cache_paths() {
        for version in ["26.3", "26.4.1"] {
            let files = libraries(version).unwrap();
            let mappings = files.last().unwrap();
            assert_eq!(
                mappings.url,
                "https://maven.fabricmc.net/net/fabricmc/intermediary/0.0.0/intermediary-0.0.0.jar"
            );
            assert_eq!(
                mappings.path,
                Path::new(&format!(
                    "libraries/net/fabricmc/intermediary/{version}/intermediary-{version}.jar"
                ))
            );
            assert_eq!(mappings.size, 572);
            assert_eq!(mappings.sha1, "29daec33f16264c910f74a926406bae5cf36d81e");
        }
    }

    #[test]
    fn unknown_releases_do_not_fall_back_to_empty_mappings() {
        assert!(libraries("1.21.10").is_err());
        assert!(libraries("26.4").is_err());
    }
}
