//! Cancellation and publication belong to one invocation, never to a pack or instance.
use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

#[cfg(test)]
mod tests;

pub const CANCELLED: &str = "Operation cancelled";

#[derive(Default)]
struct Status {
    committed: bool,
    stage: &'static str,
    file: Option<String>,
    category: Option<&'static str>,
}
struct Job {
    root: PathBuf,
    owner: std::thread::ThreadId,
    cancel: Arc<AtomicBool>,
    status: Mutex<Status>,
}
static ACTIVE: LazyLock<Mutex<HashMap<String, Arc<Job>>>> = LazyLock::new(Default::default);

pub struct Operation {
    id: String,
    job: Arc<Job>,
}

pub struct Failure {
    pub category: &'static str,
    pub stage: &'static str,
    pub file: Option<String>,
    pub message: String,
}

impl Operation {
    pub fn begin(root: &Path, stage: &'static str) -> Self {
        let id = uuid::Uuid::now_v7().to_string();
        let job = Arc::new(Job {
            owner: std::thread::current().id(),
            root: root.into(),
            cancel: Arc::new(AtomicBool::new(false)),
            status: Mutex::new(Status {
                stage,
                ..Default::default()
            }),
        });
        ACTIVE.lock().unwrap().insert(id.clone(), job.clone());
        Self { id, job }
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn flag(&self) -> &AtomicBool {
        &self.job.cancel
    }
    pub fn run<T>(&self, f: impl FnOnce() -> T) -> T {
        Context(Some(self.job.clone())).run(f)
    }
    pub fn failure(&self, message: String) -> Failure {
        let status = self.job.status.lock().unwrap();
        let category = status.category.unwrap_or("operation");
        let message =
            if message.contains("://") || message.to_ascii_lowercase().contains("authorization:") {
                "Request failed".to_owned()
            } else {
                message
            };
        Failure {
            category,
            stage: status.stage,
            file: status.file.clone(),
            message,
        }
    }
}
impl Drop for Operation {
    fn drop(&mut self) {
        ACTIVE.lock().unwrap().remove(&self.id);
    }
}

pub fn cancel(root: &Path, id: &str) -> bool {
    let active = ACTIVE.lock().unwrap();
    let Some(job) = active.get(id) else {
        return false;
    };
    if job.root != root {
        return false;
    }
    let status = job.status.lock().unwrap();
    if status.committed {
        return false;
    }
    job.cancel.store(true, Ordering::Release);
    true
}

thread_local! {static CURRENT: RefCell<Option<Arc<Job>>> = const {RefCell::new(None)};}

#[derive(Clone)]
pub(crate) struct Context(Option<Arc<Job>>);

pub(crate) fn capture() -> Context {
    CURRENT.with_borrow(|v| Context(v.clone()))
}
impl Context {
    pub(crate) fn run<T>(&self, f: impl FnOnce() -> T) -> T {
        struct Restore(Option<Arc<Job>>);
        impl Drop for Restore {
            fn drop(&mut self) {
                CURRENT.set(self.0.take());
            }
        }
        let _restore = Restore(CURRENT.replace(self.0.clone()));
        f()
    }
}

pub fn with_cancellation<T>(cancel: Arc<AtomicBool>, f: impl FnOnce() -> T) -> T {
    Context(Some(Arc::new(Job {
        owner: std::thread::current().id(),
        root: PathBuf::new(),
        cancel,
        status: Mutex::default(),
    })))
    .run(f)
}

pub fn checkpoint() -> Result<(), String> {
    if CURRENT.with_borrow(|job| {
        job.as_ref()
            .is_some_and(|j| j.cancel.load(Ordering::Acquire))
    }) {
        Err(fail("cancelled", CANCELLED))
    } else {
        Ok(())
    }
}

/// Serialize the final cancellation check with the irreversible publication.
/// This is for the *user's result*, not intermediate reusable cache files.
pub fn commit() -> Result<(), String> {
    CURRENT.with_borrow(|slot| {
        if let Some(job) = slot {
            let mut status = job.status.lock().unwrap();
            if job.cancel.load(Ordering::Acquire) {
                status.category = Some("cancelled");
                return Err(CANCELLED.into());
            }
            status.committed = true;
            status.stage = "publish";
            status.file = None;
        }
        Ok(())
    })
}

pub fn stage(stage: &'static str, file: Option<&str>) {
    CURRENT.with_borrow(|slot| {
        if let Some(job) = slot
            && job.owner == std::thread::current().id()
        {
            let mut status = job.status.lock().unwrap();
            status.stage = stage;
            status.category = None;
            if status.file.as_deref() != file {
                status.file = file.map(str::to_owned);
            }
        }
    });
}

pub(crate) fn failure_category() -> Option<&'static str> {
    CURRENT.with_borrow(|slot| slot.as_ref()?.status.lock().unwrap().category)
}

pub fn fail(category: &'static str, message: impl Into<String>) -> String {
    CURRENT.with_borrow(|slot| {
        if let Some(job) = slot
            && job.owner == std::thread::current().id()
        {
            job.status.lock().unwrap().category = Some(category);
        }
    });
    message.into()
}
