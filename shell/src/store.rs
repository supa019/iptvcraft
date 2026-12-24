use crate::{library, profile};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};
pub struct Store {
    pub data: PathBuf,
    pub access: Mutex<Access>,
}
#[derive(Default)]
pub struct Access {
    until: Option<Instant>,
    retry: Option<Instant>,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Action {
    Catalog {},
    Workspace {
        value: Option<Value>,
    },
    Sources {},
    Publish {
        id: String,
        snapshot: Value,
    },
    RemoveSource {
        id: String,
    },
    Counts {},
    Search {
        text: String,
        playlist: Option<String>,
    },
    Unlock {
        pin: String,
    },
    Lock {},
    SetPin {
        pin: Option<String>,
    },
    LockGroup {
        playlist: String,
        group: String,
        locked: bool,
    },
    Protected {},
    Connection {
        playlist: String,
    },
    Storage {},
    Imported {},
    GetState {
        key: String,
    },
    SetState {
        key: String,
        value: Value,
    },
}
impl Store {
    pub fn handle(&self, action: Action) -> Result<Value, &'static str> {
        let db = profile::db(&self.data);
        let file = self.data.join("pending.json");
        let mut access = self.access.lock().map_err(|_| "busy")?;
        match action {
            Action::Catalog {} => {
                let remaining = access
                    .until
                    .map(|t| t.saturating_duration_since(Instant::now()).as_millis())
                    .unwrap_or_default();
                let mut result = library::catalog(&db, remaining > 0)?;
                result["expires"] = json!(remaining);
                Ok(result)
            }
            Action::Workspace { value } => library::workspace(&db, value),
            Action::Sources {} => library::sources(&db, None, None),
            Action::Publish { id, snapshot } => library::sources(&db, Some(id), Some(snapshot)),
            Action::RemoveSource { id } => library::sources(&db, Some(id), None),
            Action::Counts {} => library::counts(&db),
            Action::GetState { key } => library::state(&db, &key, None),
            Action::SetState { key, value } => library::state(&db, &key, Some(value)),
            Action::Search { text, playlist } => library::search(
                &db,
                &text,
                playlist.as_deref(),
                access.until.is_some_and(|t| Instant::now() < t),
            ),
            Action::Unlock { pin } => {
                access.until = None;
                if access.retry.is_some_and(|t| t > Instant::now()) {
                    return Err("retry");
                }
                access.retry = Some(Instant::now() + Duration::from_secs(1));
                if !library::verify(&db, &pin)? {
                    return Err("pin");
                }
                access.until = Some(Instant::now() + Duration::from_secs(300));
                Ok(json!(true))
            }
            Action::Lock {} => {
                access.until = None;
                Ok(json!(true))
            }
            Action::Protected {} => Ok(json!({
                "pin": library::protected(&db)?,
                "unlocked": access.until.is_some_and(|t| Instant::now() < t)
            })),
            Action::SetPin { pin } => {
                if library::protected(&db)? && !access.until.is_some_and(|t| Instant::now() < t) {
                    return Err("locked");
                }
                library::protect(&db, pin.as_deref())?;
                access.until = None;
                Ok(json!(true))
            }
            Action::LockGroup {
                playlist,
                group,
                locked,
            } => {
                if !library::protected(&db)? {
                    return Err("pin");
                }
                if !access.until.is_some_and(|t| Instant::now() < t) {
                    return Err("locked");
                }
                library::lock_group(&db, &playlist, &group, locked)
            }
            Action::Connection { playlist } => library::connection(&db, &playlist),
            Action::Storage {} => {
                if !file.try_exists().map_err(|_| "storage")? {
                    return Ok(Value::Null);
                }
                serde_json::from_slice(&fs::read(file).map_err(|_| "storage")?)
                    .map_err(|_| "storage")
            }
            Action::Imported {} => {
                fs::remove_file(file).map_err(|_| "storage")?;
                Ok(json!(true))
            }
        }
    }
}
