use crate::{gradle_project::valid_task, preferences::checked_metadata};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io,
    path::Path,
};
use tempfile::NamedTempFile;

const HISTORY: &str = "projects.json";
const MAX_PROJECTS: usize = 12;
const MAX_TASKS: usize = 8;

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recent {
    pub root: String,
    pub java_home: String,
    pub tasks: Vec<String>,
}

fn exists(path: &Path) -> io::Result<bool> {
    match checked_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(true),
        Ok(_) => Err(io::Error::other("Expected a project history file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn read(path: &Path) -> io::Result<Vec<Recent>> {
    if !exists(path)? {
        return Ok(Vec::new());
    }
    let mut projects: Vec<Recent> = serde_json::from_slice(&fs::read(path)?)?;
    projects.truncate(MAX_PROJECTS);
    for project in &mut projects {
        project.tasks.truncate(MAX_TASKS);
    }
    Ok(projects)
}

pub fn list(data: &Path) -> Result<Vec<Recent>, String> {
    read(&data.join(HISTORY)).map_err(|e| e.to_string())
}

fn update(data: &Path, edit: impl FnOnce(&mut Vec<Recent>) -> bool) -> io::Result<()> {
    // Lock a stable sibling: publication replaces the history file itself.
    let lock_path = data.join(".projects.lock");
    if !exists(&lock_path)? {
        fs::create_dir_all(data)?;
    }
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)?;
    lock.lock()?;

    let path = data.join(HISTORY);
    let mut projects = read(&path)?;
    if edit(&mut projects) {
        let mut staged = NamedTempFile::new_in(data)?;
        serde_json::to_writer(&mut staged, &projects)?;
        staged.as_file().sync_all()?;
        staged.persist(path)?;
    }
    Ok(())
}

pub fn remember(data: &Path, root: String, java_home: String, task: String) -> Result<(), String> {
    if root.is_empty() || (!task.is_empty() && !valid_task(&task)) {
        return Err("Invalid project root or Gradle task".into());
    }
    update(data, |projects| {
        if let Some(index) = projects.iter().position(|p| p.root == root) {
            let project = &mut projects[index];
            let changed_jdk = project.java_home != java_home;
            project.java_home = java_home;
            if task.is_empty() || (index == 0 && project.tasks.first() == Some(&task)) {
                return changed_jdk;
            }
            projects[..=index].rotate_right(1);
        } else {
            projects.truncate(MAX_PROJECTS - 1);
            projects.insert(
                0,
                Recent {
                    root,
                    java_home,
                    tasks: Vec::new(),
                },
            );
        }
        if !task.is_empty() {
            let tasks = &mut projects[0].tasks;
            tasks.retain(|t| t != &task);
            tasks.truncate(MAX_TASKS - 1);
            tasks.insert(0, task);
        }
        true
    })
    .map_err(|e| e.to_string())
}

pub fn forget(data: &Path, root: String) -> Result<(), String> {
    update(data, |projects| {
        let before = projects.len();
        projects.retain(|p| p.root != root);
        projects.len() != before
    })
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn jdk_changes_preserve_recency_and_tasks_until_forgotten() {
        let dir = tempdir().unwrap();
        let data = &dir.path().join("data");
        assert!(list(data).unwrap().is_empty());
        for task in ["build", ":mod:runClient", "build"] {
            remember(data, "a".into(), "jdk1".into(), task.into()).unwrap();
        }
        remember(data, "b".into(), "jdk2".into(), String::new()).unwrap();
        remember(data, "a".into(), String::new(), String::new()).unwrap();
        let projects = list(data).unwrap();
        assert_eq!(projects[0].root, "b");
        assert!(projects[0].tasks.is_empty());
        assert_eq!(projects[1].root, "a");
        assert_eq!(projects[1].java_home, "");
        assert_eq!(projects[1].tasks, ["build", ":mod:runClient"]);

        remember(data, "a".into(), String::new(), "build".into()).unwrap();
        assert_eq!(list(data).unwrap()[0], projects[1]);
        forget(data, "a".into()).unwrap();
        forget(data, "a".into()).unwrap();
        assert_eq!(list(data).unwrap(), projects[..1]);
    }

    #[test]
    fn evicts_oldest_projects_and_tasks_on_disk() {
        let dir = tempdir().unwrap();
        let data = dir.path();
        for i in 0..=MAX_PROJECTS {
            remember(data, i.to_string(), String::new(), "build".into()).unwrap();
        }
        for i in 1..=MAX_TASKS {
            remember(data, "1".into(), String::new(), format!("run{i}")).unwrap();
        }
        let bytes = fs::read(data.join(HISTORY)).unwrap();
        let saved: Vec<Recent> = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(saved.len(), MAX_PROJECTS);
        assert_eq!(saved.last().unwrap().root, "2");
        assert_eq!(saved[0].root, "1");
        assert_eq!(saved[0].tasks.len(), MAX_TASKS);
        assert_eq!(saved[0].tasks[0], format!("run{MAX_TASKS}"));
        assert_eq!(saved[0].tasks.last().unwrap(), "run1");
    }

    #[test]
    fn concurrent_updates_preserve_both_tasks() {
        let dir = tempdir().unwrap();
        let data = dir.path();
        std::thread::scope(|scope| {
            for task in ["build", "runClient"] {
                scope.spawn(move || remember(data, "a".into(), "jdk".into(), task.into()).unwrap());
            }
        });
        let mut saved = list(data).unwrap();
        assert_eq!(saved.len(), 1);
        saved[0].tasks.sort_unstable();
        assert_eq!(saved[0].tasks, ["build", "runClient"]);
    }

    #[test]
    fn writes_only_history_fields_and_rejects_output_as_a_task() {
        let dir = tempdir().unwrap();
        let data = dir.path();
        let path = data.join(HISTORY);
        fs::write(
            &path,
            br#"[{"root":"a","java_home":"","tasks":[],"trusted":true,"log":"output"}]"#,
        )
        .unwrap();
        remember(data, "a".into(), "jdk".into(), "build".into()).unwrap();
        assert!(remember(data, "a".into(), String::new(), "build\noutput".into()).is_err());
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(
            saved,
            serde_json::json!([{"root":"a", "java_home":"jdk", "tasks":["build"]}])
        );
    }

    #[test]
    fn malformed_history_is_not_overwritten() {
        let dir = tempdir().unwrap();
        let data = dir.path();
        let path = data.join(HISTORY);
        fs::write(&path, b"[").unwrap();
        assert!(list(data).is_err());
        assert!(remember(data, "a".into(), String::new(), "build".into()).is_err());
        assert!(forget(data, "a".into()).is_err());
        assert_eq!(fs::read(path).unwrap(), b"[");
    }
}
