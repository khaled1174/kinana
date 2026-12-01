//! Test-only replacement for the OS picker. Keeps the real web client and
//! every other command intact. This feature never opens a native window.
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use tauri::{Runtime, plugin::TauriPlugin};

fn session_directory() -> Result<PathBuf, String> {
    let home = std::env::var_os("KINANA_E2E_HOME")
        .map(PathBuf::from)
        .ok_or("missing synthetic home")?;
    let session = home.parent().ok_or("missing session")?;
    if home.file_name() != Some("home".as_ref())
        || std::env::var_os("HOME").as_deref() != Some(home.as_os_str())
        || session.parent() != Some(Path::new("/private/tmp"))
        || !session
            .file_name()
            .is_some_and(|s| s.to_string_lossy().starts_with("kinana-ui-"))
        || session.canonicalize().map_err(|e| e.to_string())? != session
    {
        return Err("expected an isolated parity session".into());
    }
    Ok(session.to_owned())
}

#[tauri::command]
fn open(options: Value) -> Result<Value, String> {
    let session = session_directory()?;
    let reply = fs::read(session.join("tmp/picker-response.json")).map_err(|e| e.to_string())?;
    let reply: Value = serde_json::from_slice(&reply).map_err(|e| e.to_string())?;
    let paths: Vec<&Value> = match &reply {
        Value::Array(paths) => paths.iter().collect(),
        Value::String(_) => vec![&reply],
        Value::Null => vec![],
        _ => return Err("invalid picker fixture".into()),
    };
    for path in paths {
        let path = Path::new(path.as_str().ok_or("invalid fixture path")?);
        if !path
            .canonicalize()
            .map_err(|e| e.to_string())?
            .starts_with(&session)
        {
            return Err("picker result outside the synthetic session".into());
        }
    }
    let mut trace = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(session.join("evidence/picker-requests.jsonl"))
        .map_err(|e| e.to_string())?;
    writeln!(trace, "{options}").map_err(|e| e.to_string())?;
    Ok(reply)
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    tauri::plugin::Builder::new("dialog")
        .invoke_handler(tauri::generate_handler![open])
        .build()
}
