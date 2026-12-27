use crate::download::Artifact;

pub const VERSION: &str = "0.30.2";
pub(crate) const MAIN: &str = "org.quiltmc.loader.impl.launch.knot.KnotClient";

const FABRIC: &str = "https://maven.fabricmc.net";
const QUILT: &str = "https://maven.quiltmc.org/repository/release";

fn jar(maven: &str, path: &str, size: u64, sha1: &str) -> Artifact {
    Artifact {
        path: format!("libraries/{path}").into(),
        url: format!("{maven}/{path}"),
        size,
        sha1: sha1.into(),
    }
}

pub(crate) fn libraries() -> Vec<Artifact> {
    // Quilt selects empty mappings internally for unobfuscated Minecraft 26.x.
    vec![
        jar(
            FABRIC,
            "net/fabricmc/sponge-mixin/0.17.4+mixin.0.8.7/sponge-mixin-0.17.4+mixin.0.8.7.jar",
            1_539_080,
            "5f66cc9f59b8efaa942155a3d5a30599bf6640dd",
        ),
        jar(
            QUILT,
            "org/quiltmc/quilt-json5/1.0.4+final/quilt-json5-1.0.4+final.jar",
            25_897,
            "c7705a5fca3d4e85a8c8a1fc0c6c5758c0a0325c",
        ),
        jar(
            FABRIC,
            "org/ow2/asm/asm/9.10.1/asm-9.10.1.jar",
            126_151,
            "ada2141c0cc52ee8f5c48cd5fa4ce0e794f22236",
        ),
        jar(
            FABRIC,
            "org/ow2/asm/asm-analysis/9.10.1/asm-analysis-9.10.1.jar",
            35_140,
            "8d49f14d51f632cb1d87c88d1ceaf50db0d8af1b",
        ),
        jar(
            FABRIC,
            "org/ow2/asm/asm-commons/9.10.1/asm-commons-9.10.1.jar",
            74_840,
            "4229e4c55fd8e01c23f9fe9884075cc628aacc50",
        ),
        jar(
            FABRIC,
            "org/ow2/asm/asm-tree/9.10.1/asm-tree-9.10.1.jar",
            51_958,
            "e244332a17564c1d1572449399a842de35881be2",
        ),
        jar(
            FABRIC,
            "org/ow2/asm/asm-util/9.10.1/asm-util-9.10.1.jar",
            95_628,
            "7bb9d450e8d4cbf9f9e04096c44bbfe7fba80b15",
        ),
        jar(
            QUILT,
            "org/quiltmc/quilt-config/1.3.3/quilt-config-1.3.3.jar",
            155_315,
            "0545505bf3582359ec2bcafb14435a0621bca583",
        ),
        jar(
            QUILT,
            "org/quiltmc/quilt-loader/0.30.2/quilt-loader-0.30.2.jar",
            3_159_782,
            "6d9a96b5d366ea2d7c008a182c5148080dadfacb",
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unobfuscated_client_uses_only_runtime_jars() {
        let files = libraries();
        let names: Vec<_> = files
            .iter()
            .map(|file| file.path.file_name().unwrap().to_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "sponge-mixin-0.17.4+mixin.0.8.7.jar",
                "quilt-json5-1.0.4+final.jar",
                "asm-9.10.1.jar",
                "asm-analysis-9.10.1.jar",
                "asm-commons-9.10.1.jar",
                "asm-tree-9.10.1.jar",
                "asm-util-9.10.1.jar",
                "quilt-config-1.3.3.jar",
                &format!("quilt-loader-{VERSION}.jar"),
            ]
        );
    }

    #[test]
    fn cache_paths_match_official_maven_sources() {
        for file in libraries() {
            let path = file.path.strip_prefix("libraries").unwrap();
            let maven = if path.starts_with("org/quiltmc") {
                QUILT
            } else {
                FABRIC
            };
            let relative = path.to_str().unwrap().replace('\\', "/");
            assert_eq!(file.url, format!("{maven}/{relative}"));
        }
    }
}
