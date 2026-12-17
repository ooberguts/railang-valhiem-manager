use std::ffi::{CStr, CString, c_char, c_void};
use std::path::Path;

use serde_json::{Value, json};

use crate::installer::Result;

type Progress = extern "C" fn(*mut c_void, *const c_char);

unsafe extern "C" {
    fn railang_run_window();
}

pub fn run() -> Result<()> {
    unsafe { railang_run_window() };
    Ok(())
}

#[unsafe(no_mangle)]
extern "C" fn railang_request(
    action: *const c_char,
    game: *const c_char,
    target: *const c_char,
    key: *const c_char,
    progress: Option<Progress>,
    context: *mut c_void,
) -> *mut c_char {
    // AppKit owns these UTF-8 strings for the duration of this call.
    let text = |ptr| {
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned()
    };
    let mut report = |line: String| {
        if let (Some(callback), Ok(line)) = (progress, CString::new(line)) {
            callback(context, line.as_ptr());
        }
    };
    let response = request(
        &text(action),
        &text(game),
        &text(target),
        &text(key),
        &mut report,
    );
    let response = response.unwrap_or_else(|error| json!({ "error": error.to_string() }));
    CString::new(response.to_string()).unwrap().into_raw()
}

#[unsafe(no_mangle)]
extern "C" fn railang_free(value: *mut c_char) {
    unsafe { drop(CString::from_raw(value)) };
}

fn request(
    action: &str,
    game: &str,
    target: &str,
    key: &str,
    report: &mut dyn FnMut(String),
) -> Result<Value> {
    match action {
        "html" => return Ok(json!({ "html": crate::dashboard::html() })),
        "character-name" => {
            return Ok(json!({ "name": crate::characters::name(Path::new(key))? }));
        }
        "character-rename" => {
            crate::macos::ensure_game_closed()?;
            let data: Value = serde_json::from_str(key)?;
            let path = data["path"].as_str().ok_or("Missing character path")?;
            let name = data["name"].as_str().ok_or("Missing character name")?;
            let backup = crate::characters::rename(
                Path::new(path),
                name,
                &crate::macos::data_dir().join("character-backups"),
            )?;
            return Ok(json!({ "backup": backup }));
        }
        _ => return crate::dashboard::request(action, game, target, key, report),
    }
}
