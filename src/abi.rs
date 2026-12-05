use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::ipc::HazkeyIpcClient;
use crate::session::HazkeySessionPool;
use crate::types::{
    CommittedSegment, ConfigField, ConfigFieldKind, ConfigSchema, ConvertRequest,
    NativeModuleManifest, PluginMetadata, PreeditBuffer, PreeditOp, SelectOption,
    SessionIntentContextOwned, SessionIntentOutcome, SessionState, SlotKind,
};

fn build_manifest() -> NativeModuleManifest {
    NativeModuleManifest {
        plugins: vec![
            PluginMetadata {
                id: "hazkey.preedit".into(),
                name: "Hazkey Preedit (hazkey-server)".into(),
                version: "0.1.0".into(),
                provides: vec![SlotKind::Preedit],
                config_schema: ConfigSchema {
                    plugin_id: "hazkey.preedit".into(),
                    display_name: "Hazkey Preedit".into(),
                    description: Some("Uses hazkey-server composing & live-conversion state".into()),
                    fields: Vec::new(),
                    custom_actions: Vec::new(),
                },
            },
            PluginMetadata {
                id: "hazkey.segmenter".into(),
                name: "Hazkey Segmenter (hazkey-server)".into(),
                version: "0.1.0".into(),
                provides: vec![SlotKind::Segmenter],
                config_schema: ConfigSchema {
                    plugin_id: "hazkey.segmenter".into(),
                    display_name: "Hazkey Segmenter".into(),
                    description: Some("Uses hazkey-server prefix/sub-hiragana splitting".into()),
                    fields: Vec::new(),
                    custom_actions: Vec::new(),
                },
            },
            PluginMetadata {
                id: "hazkey.converter".into(),
                name: "Hazkey Converter + Zenzai (hazkey-server)".into(),
                version: "0.1.0".into(),
                provides: vec![SlotKind::Converter],
                config_schema: hazkey_converter_schema(),
            },
        ],
    }
}

fn hazkey_converter_schema() -> ConfigSchema {
    ConfigSchema {
        plugin_id: "hazkey.converter".to_string(),
        display_name: "Hazkey Converter + Zenzai (hazkey-server)".to_string(),
        description: Some(
            "Connects to hazkey-server (AzooKeyKanaKanjiConverter + Zenzai LLM conversion) with live conversion and prefix completion"
                .to_string(),
        ),
        fields: vec![
            ConfigField {
                key: "zenzai_enable".to_string(),
                label: "Enable Zenzai Neural Conversion".to_string(),
                description: Some("Uses local llama.cpp Zenzai model inside hazkey-server".into()),
                scope: None,
                spec: ConfigFieldKind::Toggle { default: true },
            },
            ConfigField {
                key: "zenzai_infer_limit".to_string(),
                label: "Zenzai Inference Step Limit".to_string(),
                description: None,
                scope: None,
                spec: ConfigFieldKind::IntRange { min: 1, max: 50, step: 1, default: 10 },
            },
            ConfigField {
                key: "zenzai_contextual_mode".to_string(),
                label: "Use Surrounding Text Context for Zenzai".to_string(),
                description: None,
                scope: None,
                spec: ConfigFieldKind::Toggle { default: true },
            },
            ConfigField {
                key: "auto_convert_mode".to_string(),
                label: "Live Conversion Mode".to_string(),
                description: None,
                scope: None,
                spec: ConfigFieldKind::Select {
                    options: vec![
                        SelectOption { value: "multiple_chars".into(), label: "For Multiple Characters (Default)".into() },
                        SelectOption { value: "always".into(), label: "Always".into() },
                        SelectOption { value: "disabled".into(), label: "Disabled".into() },
                    ],
                    default: "multiple_chars".into(),
                },
            },
            ConfigField {
                key: "suggestion_list_mode".to_string(),
                label: "Suggestion List Mode".to_string(),
                description: None,
                scope: None,
                spec: ConfigFieldKind::Select {
                    options: vec![
                        SelectOption { value: "predictive".into(), label: "Show Predictive Results".into() },
                        SelectOption { value: "normal".into(), label: "Show Normal Results".into() },
                        SelectOption { value: "disabled".into(), label: "Disabled".into() },
                    ],
                    default: "predictive".into(),
                },
            },
            ConfigField {
                key: "num_suggestions".to_string(),
                label: "Suggestion Count".to_string(),
                description: None,
                scope: None,
                spec: ConfigFieldKind::IntRange { min: 1, max: 9, step: 1, default: 5 },
            },
            ConfigField {
                key: "num_candidates_per_page".to_string(),
                label: "Candidates Per Page".to_string(),
                description: None,
                scope: None,
                spec: ConfigFieldKind::IntRange { min: 1, max: 9, step: 1, default: 9 },
            },
            ConfigField {
                key: "use_input_history".to_string(),
                label: "Enable Learning History".to_string(),
                description: Some("[Learning] Persist input history inside hazkey-server".into()),
                scope: Some("module".into()),
                spec: ConfigFieldKind::Toggle { default: true },
            },
            ConfigField {
                key: "use_zenzai_custom_weight".to_string(),
                label: "Use Custom Zenzai GGUF Weight".to_string(),
                description: Some("[Model] Override default Zenzai GGUF weight file".into()),
                scope: Some("module".into()),
                spec: ConfigFieldKind::Toggle { default: false },
            },
            ConfigField {
                key: "zenzai_weight_path".to_string(),
                label: "Custom Zenzai Weight Path (.gguf)".to_string(),
                description: Some("[Model] Path to GGUF model".into()),
                scope: Some("module".into()),
                spec: ConfigFieldKind::FilePath { default: String::new() },
            },
            ConfigField {
                key: "zenzai_profile".to_string(),
                label: "Zenzai Persona Profile".to_string(),
                description: Some("[Profile] Zenzai prompt profile".into()),
                scope: Some("module".into()),
                spec: ConfigFieldKind::Text { default: String::new() },
            },
            ConfigField {
                key: "zenzai_topic".to_string(),
                label: "Zenzai Topic Hint".to_string(),
                description: Some("[Profile] Zenzai prompt topic".into()),
                scope: Some("module".into()),
                spec: ConfigFieldKind::Text { default: String::new() },
            },
            ConfigField {
                key: "zenzai_style".to_string(),
                label: "Zenzai Writing Style".to_string(),
                description: Some("[Profile] Zenzai prompt style".into()),
                scope: Some("module".into()),
                spec: ConfigFieldKind::Text { default: String::new() },
            },
            ConfigField {
                key: "zenzai_preference".to_string(),
                label: "Zenzai Preference Hint".to_string(),
                description: Some("[Profile] Zenzai prompt preference".into()),
                scope: Some("module".into()),
                spec: ConfigFieldKind::Text { default: String::new() },
            },
        ],
        custom_actions: Vec::new(),
    }
}

struct ModuleHandle {
    pool: HazkeySessionPool,
}

fn alloc_c_string(s: String, out_ptr: *mut *mut c_char, out_len: *mut usize) {
    let bytes = s.into_bytes();
    let len = bytes.len();
    let boxed = bytes.into_boxed_slice();
    let raw = Box::into_raw(boxed) as *mut c_char;
    unsafe {
        if !out_ptr.is_null() {
            *out_ptr = raw;
        }
        if !out_len.is_null() {
            *out_len = len;
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn keybay_module_abi_version() -> u32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn keybay_module_manifest_json(
    out_ptr: *mut *mut c_char,
    out_len: *mut usize,
) -> bool {
    match serde_json::to_string(&build_manifest()) {
        Ok(json) => {
            alloc_c_string(json, out_ptr, out_len);
            true
        }
        Err(_) => false,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn keybay_module_create(
    config_json: *const c_char,
    config_len: usize,
    err_ptr: *mut *mut c_char,
    err_len: *mut usize,
) -> *mut c_void {
    let cfg_str = if config_json.is_null() || config_len == 0 {
        "{}"
    } else {
        let bytes = unsafe { std::slice::from_raw_parts(config_json as *const u8, config_len) };
        match std::str::from_utf8(bytes) {
            Ok(s) => s,
            Err(e) => {
                alloc_c_string(e.to_string(), err_ptr, err_len);
                return ptr::null_mut();
            }
        }
    };

    let pool = HazkeySessionPool::new(HazkeyIpcClient::new(None));
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(cfg_str)
        && let Some(conv_cfg) = val.get("hazkey.converter")
    {
        if let Err(e) = pool.sync_plugin_config(conv_cfg) {
            tracing::warn!("hazkey.converter config sync deferred/failed: {e}");
        }
    }

    Box::into_raw(Box::new(ModuleHandle { pool })) as *mut c_void
}

#[unsafe(no_mangle)]
pub extern "C" fn keybay_module_call(
    handle: *mut c_void,
    slot_id: *const c_char,
    op: *const c_char,
    input_json: *const c_char,
    input_len: usize,
    out_ptr: *mut *mut c_char,
    out_len: *mut usize,
    err_ptr: *mut *mut c_char,
    err_len: *mut usize,
) -> c_int {
    if handle.is_null() || slot_id.is_null() || op.is_null() {
        alloc_c_string("null argument passed to keybay_module_call".into(), err_ptr, err_len);
        return 1;
    }

    let module = unsafe { &*(handle as *const ModuleHandle) };
    let slot_str = unsafe { CStr::from_ptr(slot_id) }.to_string_lossy();
    let op_str = unsafe { CStr::from_ptr(op) }.to_string_lossy();
    let input_str = if input_json.is_null() || input_len == 0 {
        "{}"
    } else {
        let bytes = unsafe { std::slice::from_raw_parts(input_json as *const u8, input_len) };
        match std::str::from_utf8(bytes) {
            Ok(s) => s,
            Err(e) => {
                alloc_c_string(e.to_string(), err_ptr, err_len);
                return 1;
            }
        }
    };

    match dispatch_call(&module.pool, &slot_str, &op_str, input_str) {
        Ok(out) => {
            alloc_c_string(out, out_ptr, out_len);
            0
        }
        Err(e) => {
            alloc_c_string(e.to_string(), err_ptr, err_len);
            2
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn keybay_module_destroy(handle: *mut c_void) {
    if !handle.is_null() {
        unsafe { drop(Box::from_raw(handle as *mut ModuleHandle)) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn keybay_module_free_str(ptr: *mut c_char, len: usize) {
    if !ptr.is_null() {
        unsafe {
            let slice = std::slice::from_raw_parts_mut(ptr as *mut u8, len);
            drop(Box::from_raw(slice as *mut [u8]));
        }
    }
}

fn dispatch_call(
    pool: &HazkeySessionPool,
    _slot_id: &str,
    op: &str,
    input_json: &str,
) -> Result<String> {
    match op {
        "apply_edit" => {
            #[derive(Deserialize)]
            struct Req {
                state: PreeditBuffer,
                op: PreeditOp,
            }
            let req: Req = serde_json::from_str(input_json)?;
            let next = pool.apply_preedit_edit(&req.state, req.op)?;
            Ok(serde_json::to_string(&next)?)
        }
        "segment" => {
            #[derive(Deserialize)]
            struct Req {
                text: String,
                #[serde(default)]
                cursor_byte: usize,
                #[serde(default)]
                locked_splits: Vec<usize>,
            }
            let req: Req = serde_json::from_str(input_json)?;
            let segs = pool.segment_text(&req.text, req.cursor_byte, &req.locked_splits)?;
            Ok(serde_json::to_string(&segs)?)
        }
        "convert" => {
            let req: ConvertRequest = serde_json::from_str(input_json)?;
            let out = pool.convert_request(&req)?;
            Ok(serde_json::to_string(&out)?)
        }
        "on_commit" => {
            let committed: Vec<CommittedSegment> = serde_json::from_str(input_json)?;
            pool.on_commit_segments(&committed)?;
            Ok("{}".to_string())
        }
        "handle_session_intent" => {
            #[derive(Deserialize)]
            struct Req {
                #[allow(dead_code)]
                session_id: u64,
                state: SessionState,
                #[allow(dead_code)]
                intent: crate::types::Intent,
                #[allow(dead_code)]
                context: SessionIntentContextOwned,
            }
            #[derive(Serialize)]
            struct Resp {
                outcome: Option<SessionIntentOutcome>,
                state: SessionState,
            }
            let req: Req = serde_json::from_str(input_json)?;
            Ok(serde_json::to_string(&Resp {
                outcome: None,
                state: req.state,
            })?)
        }
        "reset_session" => {
            #[derive(Deserialize)]
            struct Req {
                session_id: u64,
            }
            let req: Req = serde_json::from_str(input_json)?;
            pool.reset_session(req.session_id)?;
            Ok("{}".to_string())
        }
        "close_session" => {
            #[derive(Deserialize)]
            struct Req {
                session_id: u64,
            }
            let req: Req = serde_json::from_str(input_json)?;
            pool.close_session(req.session_id);
            Ok("{}".to_string())
        }
        "native_invoke" => {
            #[derive(Deserialize)]
            struct Req {
                method: String,
            }
            let req: Req = serde_json::from_str(input_json)?;
            if req.method == "ping" {
                Ok(serde_json::to_string(&pool.query_config_summary()?)?)
            } else {
                anyhow::bail!("unknown hazkey native method '{}'", req.method)
            }
        }
        other => anyhow::bail!("unsupported hazkey module op '{other}'"),
    }
}
