use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
};

use crate::assets::{self, Kind};
use serde::Deserialize;
use serde_json::json;
use tempfile::NamedTempFile;

use super::{
    Archive, INVALID, PackPage, PackProject, PackRelease, Request, Version, api, client, directory,
    fetch_with, releases_with, search_page_with, validate_path,
};

#[cfg(test)]
use super::search_with;
#[cfg(test)]
mod tests;

pub fn search_content_page(
    kind: &str,
    query: &str,
    game: &str,
    offset: u32,
) -> Result<PackPage, String> {
    let content = Content::new(kind, game)?;
    search_page_with(&|url| client("Modrinth")(url), Some(content), query, offset)
}

pub fn search_content(
    kind: &str,
    query: &str,
    game: &str,
    offset: u32,
) -> Result<Vec<PackProject>, String> {
    search_content_page(kind, query, game, offset).map(|page| page.projects)
}

pub fn content_releases(kind: &str, project: &str, game: &str) -> Result<Vec<PackRelease>, String> {
    let content = Content::new(kind, game)?;
    releases_with(&|url| client("Modrinth")(url), Some(content), project)
}

pub fn fetch_content(
    cache: &Path,
    kind: &str,
    project: &str,
    version: &str,
    game: &str,
) -> Result<PathBuf, String> {
    let content = Content::new(kind, game)?;
    fetch_with(
        &|url| client("Modrinth")(url),
        Some(content),
        cache,
        project,
        version,
    )
}

#[derive(Clone, Copy)]
pub(super) struct Content<'a> {
    kind: &'a str,
    game: &'a str,
    loaders: &'static [&'static str],
}

impl<'a> Content<'a> {
    fn new(kind: &'a str, game: &'a str) -> Result<Self, String> {
        let loaders: &[&str] = match kind {
            "resourcepack" => &["minecraft"],
            "shader" => &["iris", "optifine", "canvas"],
            "datapack" => &["datapack"],
            _ => return Err("Unsupported Modrinth content type".into()),
        };
        if game.trim() != game || validate_path(game, 1).is_err() {
            return Err("Invalid Minecraft version".into());
        }
        Ok(Self {
            kind,
            game,
            loaders,
        })
    }

    pub(super) fn facets(self) -> String {
        json!([
            [format!("project_type:{}", self.kind)],
            [format!("versions:{}", self.game)]
        ])
        .to_string()
    }

    pub(super) fn matches_project(self, kind: &str, tags: &[String], games: &[String]) -> bool {
        // V2 reports multi-loader data packs as mods, with the datapack loader
        // in search categories and in the project's loaders.
        (kind == self.kind
            || (self.kind == "datapack" && kind == "mod" && tags.iter().any(|t| t == "datapack")))
            && games.iter().any(|game| game == self.game)
    }

    pub(super) fn require_project(
        self,
        request: &Request<'_>,
        project: &str,
    ) -> Result<(), String> {
        #[derive(Deserialize)]
        struct Project {
            id: String,
            project_type: String,
            loaders: Vec<String>,
            game_versions: Vec<String>,
        }
        let row: Project = api(request, &format!("project/{project}"), &[])?;
        if row.id != project
            || !self.matches_project(&row.project_type, &row.loaders, &row.game_versions)
        {
            return Err(INVALID.into());
        }
        Ok(())
    }

    pub(super) fn versions(
        self,
        request: &Request<'_>,
        path: &str,
    ) -> Result<Vec<Version>, String> {
        api(
            request,
            path,
            &[
                ("include_changelog", "false"),
                ("game_versions", &json!([self.game]).to_string()),
                ("loaders", &json!(self.loaders).to_string()),
            ],
        )
    }

    pub(super) fn compatible(self, version: &Version) -> bool {
        version.game_versions.iter().any(|game| game == self.game)
            && version
                .loaders
                .iter()
                .any(|l| self.loaders.contains(&l.as_str()))
    }

    pub(super) fn cache(
        self,
        request: &Request<'_>,
        cache: &Path,
        file: &Archive,
    ) -> io::Result<PathBuf> {
        directory(cache)?;
        let folder = cache.join("modrinth");
        directory(&folder)?;
        let folder = folder.join(file.hashes.sha512.to_ascii_lowercase());
        directory(&folder)?;
        let path = folder.join(&file.filename);
        match path.symlink_metadata() {
            Ok(meta) if meta.is_file() && meta.len() == file.size => {
                let cached = File::open(&path)?;
                file.verify(&cached, io::sink())?;
                self.check_zip(&cached)?;
                crate::operation::commit()
                    .map_err(|e| io::Error::new(io::ErrorKind::Interrupted, e))?;
            }
            Ok(_) => return Err(io::Error::other("Unexpected Modrinth cache entry")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let mut staged = NamedTempFile::new_in(folder)?;
                crate::operation::checkpoint()
                    .map_err(|e| io::Error::new(io::ErrorKind::Interrupted, e))?;
                crate::network::refresh().map_err(io::Error::other)?;
                if crate::download::offline() {
                    return Err(io::Error::other(super::OFFLINE));
                }
                let body = request(&file.url).map_err(io::Error::other)?;
                file.verify(body.into_reader(), &mut staged)?;
                self.check_zip(staged.as_file())?;
                crate::operation::commit()
                    .map_err(|e| io::Error::new(io::ErrorKind::Interrupted, e))?;
                staged.persist_noclobber(&path).map_err(|e| e.error)?;
            }
            Err(e) => return Err(e),
        }
        Ok(path)
    }

    fn check_zip(self, file: &File) -> io::Result<()> {
        let kind = match self.kind {
            "shader" => Kind::Shader,
            "datapack" => Kind::Data,
            _ => Kind::Resource,
        };
        assets::inspect(file, kind)
    }
}
