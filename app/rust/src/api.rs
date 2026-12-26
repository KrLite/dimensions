use dimensions_core::library;
use std::path::PathBuf;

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

fn root() -> Result<PathBuf, String> {
    dirs::data_local_dir()
        .map(|path| path.join("Dimensions").join("instances"))
        .ok_or_else(|| "Cannot locate the application data directory".into())
}

pub fn list_instances() -> Result<Vec<Instance>, String> {
    Ok(library::list(&root()?)?
        .into_iter()
        .map(Into::into)
        .collect())
}

pub fn create_instance(name: String, version: String, fabric: bool) -> Result<Instance, String> {
    library::create(&root()?, name, version, fabric).map(Into::into)
}
