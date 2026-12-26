use crate::frb_generated::StreamSink;
use dimensions_core::{
    library,
    runtime::{self, Phase},
};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};

pub struct Instance {
    pub id: String,
    pub name: String,
    pub version: String,
    pub fabric: bool,
}

impl From<library::Instance> for Instance {
    fn from(value: library::Instance) -> Self {
        Self {
            id: value.id,
            name: value.name,
            version: value.version,
            fabric: value.fabric,
        }
    }
}

fn data(preview: bool) -> Result<PathBuf, String> {
    dirs::data_local_dir()
        .map(|path| {
            path.join(if preview {
                "Dimensions Preview"
            } else {
                "Dimensions"
            })
        })
        .ok_or_else(|| "Cannot locate the application data directory".into())
}

pub fn list_instances(preview: bool) -> Result<Vec<Instance>, String> {
    Ok(library::list(&data(preview)?.join("instances"))?
        .into_iter()
        .map(Into::into)
        .collect())
}

pub fn create_instance(
    name: String,
    version: String,
    fabric: bool,
    preview: bool,
) -> Result<Instance, String> {
    library::create(&data(preview)?.join("instances"), name, version, fabric).map(Into::into)
}

pub enum DemoStage {
    Metadata,
    Java,
    Libraries,
    Assets,
    Starting,
    Running,
}

pub struct DemoProgress {
    pub stage: DemoStage,
    pub verified: u32,
    pub total: u32,
}

// The launch boundary and cancellation are serialized: an accepted cancel never spawns Java.
static PREPARING: Mutex<Option<bool>> = Mutex::new(None);
static CANCEL: AtomicBool = AtomicBool::new(false);

pub fn cancel_demo() -> bool {
    let state = PREPARING.lock().unwrap();
    if *state != Some(true) {
        return false;
    }
    CANCEL.store(true, Ordering::Release);
    true
}

pub fn play_demo(id: String, preview: bool, sink: StreamSink<DemoProgress>) {
    // The generated Dart stream does not await the bridge function's return value.
    if let Err(error) = run_demo(id, preview, &sink) {
        let _ = sink.add_error(error);
    }
}

fn run_demo(id: String, preview: bool, sink: &StreamSink<DemoProgress>) -> Result<(), String> {
    let root = data(preview)?;
    {
        let mut state = PREPARING.lock().unwrap();
        if state.is_some() {
            return Err("A demo is already active".into());
        }
        CANCEL.store(false, Ordering::Release);
        *state = Some(true);
    }
    let result = runtime::play_demo(&root, &id, &CANCEL, &|phase, verified, total| {
        let stage = match phase {
            Phase::Metadata => DemoStage::Metadata,
            Phase::Java => DemoStage::Java,
            Phase::Libraries => DemoStage::Libraries,
            Phase::Assets => DemoStage::Assets,
            Phase::Starting => {
                *PREPARING.lock().unwrap() = Some(false);
                DemoStage::Starting
            }
            Phase::Running => DemoStage::Running,
        };
        if total > 200 && verified != total && !verified.is_multiple_of(20) {
            return;
        }
        if sink
            .add(DemoProgress {
                stage,
                verified: verified as u32,
                total: total as u32,
            })
            .is_err()
        {
            cancel_demo();
        }
    });
    let mut state = PREPARING.lock().unwrap();
    *state = None;
    if CANCEL.load(Ordering::Acquire) {
        Ok(())
    } else {
        result
    }
}
