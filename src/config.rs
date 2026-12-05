use anyhow::{Context, Result};
use serde_json::json;

use crate::proto::hazkey::{config, request_envelope, response_envelope};
use crate::session::HazkeySessionPool;

impl HazkeySessionPool {
    pub fn sync_plugin_config(&self, cfg: &serde_json::Value) -> Result<()> {
        if let Some(ps) = cfg.get("num_candidates_per_page").and_then(|v| v.as_u64()) {
            self.set_page_size(ps as u32);
        }
        if self.is_config_cached(cfg) {
            return Ok(());
        }

        let resp = self.send_req(request_envelope::Payload::GetConfig(config::GetConfig {}))?;
        let Some(response_envelope::Payload::CurrentConfig(cur)) = resp.payload else {
            return Ok(());
        };
        let mut profiles = cur.profiles;
        if profiles.is_empty() {
            return Ok(());
        }

        let prof = &mut profiles[0];
        let prev_zenzai_enable = prof.zenzai_enable;
        let prev_weight = prof.zenzai_weight_path.clone();
        let prev_custom_weight = prof.use_zenzai_custom_weight;
        let prev_device = prof.zenzai_backend_device_name.clone();

        apply_zenzai_fields(prof, cfg);
        apply_ui_and_history_fields(prof, cfg);

        let reload_needed = prof.zenzai_enable != prev_zenzai_enable
            || prof.zenzai_weight_path != prev_weight
            || prof.use_zenzai_custom_weight != prev_custom_weight
            || prof.zenzai_backend_device_name != prev_device;

        let _ = self.send_req(request_envelope::Payload::SetConfig(config::SetConfig {
            file_hashes: cur.file_hashes,
            profiles,
        }))?;
        if reload_needed {
            let _ = self.send_req(request_envelope::Payload::ReloadZenzaiModel(
                config::ReloadZenzaiModel {},
            ));
        }

        self.cache_synced_config(cfg.clone());
        Ok(())
    }

    pub fn query_config_summary(&self) -> Result<serde_json::Value> {
        let resp = self
            .send_req(request_envelope::Payload::GetConfig(config::GetConfig {}))
            .context("failed to query hazkey-server GetConfig")?;
        match resp.payload {
            Some(response_envelope::Payload::CurrentConfig(cur)) => {
                let first_prof = cur.profiles.first();
                Ok(json!({
                    "ok": true,
                    "backend": "hazkey-server",
                    "zenzai_model_available": cur.zenzai_model_available,
                    "zenzai_model_path": cur.zenzai_model_path,
                    "zenzai_enable": first_prof.and_then(|p| p.zenzai_enable),
                }))
            }
            _ => Ok(json!({"ok": false, "backend": "hazkey-server"})),
        }
    }
}

fn apply_zenzai_fields(prof: &mut config::Profile, cfg: &serde_json::Value) {
    if let Some(v) = cfg.get("zenzai_enable").and_then(|v| v.as_bool()) {
        prof.use_default_zenzai_settings = Some(false);
        prof.zenzai_enable = Some(v);
    }
    if let Some(v) = cfg.get("zenzai_infer_limit").and_then(|v| v.as_i64()) {
        prof.use_default_zenzai_settings = Some(false);
        prof.zenzai_infer_limit = Some(v.clamp(1, 50) as i32);
    }
    if let Some(v) = cfg.get("zenzai_contextual_mode").and_then(|v| v.as_bool()) {
        prof.use_default_zenzai_settings = Some(false);
        prof.zenzai_contextual_mode = Some(v);
    }
    if let Some(v) = cfg.get("use_zenzai_custom_weight").and_then(|v| v.as_bool()) {
        prof.use_default_zenzai_settings = Some(false);
        prof.use_zenzai_custom_weight = Some(v);
    }
    if let Some(v) = cfg.get("zenzai_weight_path").and_then(|v| v.as_str()) {
        prof.zenzai_weight_path = Some(v.to_string());
    }
    if let Some(v) = cfg.get("zenzai_backend_device_name").and_then(|v| v.as_str())
        && !v.is_empty()
    {
        prof.zenzai_backend_device_name = Some(v.to_string());
    }
    if let Some(v) = cfg.get("zenzai_profile").and_then(|v| v.as_str()) {
        prof.zenzai_profile = Some(v.to_string());
    }
    if let Some(v) = cfg.get("zenzai_topic").and_then(|v| v.as_str()) {
        prof.zenzai_topic = Some(v.to_string());
    }
    if let Some(v) = cfg.get("zenzai_style").and_then(|v| v.as_str()) {
        prof.zenzai_style = Some(v.to_string());
    }
    if let Some(v) = cfg.get("zenzai_preference").and_then(|v| v.as_str()) {
        prof.zenzai_preference = Some(v.to_string());
    }
}

fn apply_ui_and_history_fields(prof: &mut config::Profile, cfg: &serde_json::Value) {
    if let Some(v) = cfg.get("auto_convert_mode").and_then(|v| v.as_str()) {
        prof.use_default_input_ui_settings = Some(false);
        prof.auto_convert_mode = Some(match v {
            "disabled" => config::profile::AutoConvertMode::AutoConvertDisabled as i32,
            "always" => config::profile::AutoConvertMode::AutoConvertAlways as i32,
            _ => config::profile::AutoConvertMode::AutoConvertForMultipleChars as i32,
        });
    }
    if let Some(v) = cfg.get("aux_text_mode").and_then(|v| v.as_str()) {
        prof.use_default_input_ui_settings = Some(false);
        prof.aux_text_mode = Some(match v {
            "disabled" => config::profile::AuxTextMode::AuxTextDisabled as i32,
            "always" => config::profile::AuxTextMode::AuxTextShowAlways as i32,
            _ => config::profile::AuxTextMode::AuxTextShowWhenCursorNotAtEnd as i32,
        });
    }
    if let Some(v) = cfg.get("suggestion_list_mode").and_then(|v| v.as_str()) {
        prof.use_default_input_ui_settings = Some(false);
        prof.suggestion_list_mode = Some(match v {
            "disabled" => config::profile::SuggestionListMode::SuggestionListDisabled as i32,
            "normal" => {
                config::profile::SuggestionListMode::SuggestionListShowNormalResults as i32
            }
            _ => config::profile::SuggestionListMode::SuggestionListShowPredictiveResults as i32,
        });
    }
    if let Some(v) = cfg.get("num_suggestions").and_then(|v| v.as_i64()) {
        prof.use_default_input_ui_settings = Some(false);
        prof.num_suggestions = Some(v.clamp(1, 9) as i32);
    }
    if let Some(v) = cfg.get("num_candidates_per_page").and_then(|v| v.as_i64()) {
        prof.use_default_conversion_ui_settings = Some(false);
        prof.num_candidates_per_page = Some(v.clamp(1, 9) as i32);
    }
    if let Some(v) = cfg.get("use_input_history").and_then(|v| v.as_bool()) {
        prof.use_default_history_settings = Some(false);
        prof.use_input_history = Some(v);
    }
}
