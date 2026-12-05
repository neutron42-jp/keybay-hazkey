use std::collections::HashMap;
use std::sync::Mutex;

use anyhow::Result;
use crate::types::{
    Candidate, CandidatePagingInfo, InputMode, Intent, PreeditBuffer, Segment,
    SessionIntentOutcome, SessionPhase, SessionState, StyledSpan, TranslitTarget,
};
use serde_json::json;

use crate::ipc::HazkeyIpcClient;
use crate::proto::hazkey::commands;
use crate::proto::hazkey::{RequestEnvelope, ResponseEnvelope, request_envelope, response_envelope};

#[derive(Debug, Clone)]
struct HazkeySessionMeta {
    is_direct_conversion: bool,
    live_text_index: i32,
    sub_hiragana: Vec<String>,
}

impl Default for HazkeySessionMeta {
    fn default() -> Self {
        Self {
            is_direct_conversion: false,
            live_text_index: -1,
            sub_hiragana: Vec::new(),
        }
    }
}

/// Manages `hazkey-server` IPC sessions (including Zenzai neural conversion).
pub struct HazkeySessionPool {
    client: HazkeyIpcClient,
    inner: Mutex<HazkeyPoolInner>,
}

struct HazkeyPoolInner {
    active_session: Option<u64>,
    sessions: HashMap<u64, HazkeySessionMeta>,
    default_page_size: u32,
    last_synced_config: Option<serde_json::Value>,
}

impl HazkeySessionPool {
    pub fn new(client: HazkeyIpcClient) -> Self {
        Self {
            client,
            inner: Mutex::new(HazkeyPoolInner {
                active_session: None,
                sessions: HashMap::new(),
                default_page_size: 9,
                last_synced_config: None,
            }),
        }
    }

    pub fn client(&self) -> &HazkeyIpcClient {
        &self.client
    }

    pub fn set_page_size(&self, page_size: u32) {
        self.inner.lock().expect("hazkey lock").default_page_size = page_size.clamp(1, 9);
    }

    pub(crate) fn is_config_cached(&self, cfg: &serde_json::Value) -> bool {
        self.inner
            .lock()
            .expect("hazkey lock")
            .last_synced_config
            .as_ref()
            == Some(cfg)
    }

    pub(crate) fn cache_synced_config(&self, cfg: serde_json::Value) {
        self.inner.lock().expect("hazkey lock").last_synced_config = Some(cfg);
    }

    pub(crate) fn send_req(&self, payload: request_envelope::Payload) -> Result<ResponseEnvelope> {
        self.client.transact(&RequestEnvelope {
            payload: Some(payload),
        })
    }

    pub fn close_session(&self, session_id: u64) {
        let was_active = {
            let mut guard = self.inner.lock().expect("hazkey lock");
            guard.sessions.remove(&session_id);
            guard.active_session == Some(session_id)
        };
        if was_active {
            let _ = self.send_req(request_envelope::Payload::SaveLearningData(
                commands::SaveLearningData {},
            ));
            let _ = self.send_req(request_envelope::Payload::NewComposingText(
                commands::NewComposingText {},
            ));
            self.inner.lock().expect("hazkey lock").active_session = None;
        }
    }

    pub fn reset_session(&self, session_id: u64) -> Result<()> {
        let mut guard = self.inner.lock().expect("hazkey lock");
        guard.sessions.remove(&session_id);
        let should_reset = guard.active_session.is_none() || guard.active_session == Some(session_id);
        drop(guard);
        if should_reset {
            let _ = self.send_req(request_envelope::Payload::SaveLearningData(
                commands::SaveLearningData {},
            ));
            let _ = self.send_req(request_envelope::Payload::NewComposingText(
                commands::NewComposingText {},
            ));
        }
        Ok(())
    }

    fn ensure_active_session(&self, session_id: u64) -> Result<()> {
        let switched = {
            let mut guard = self.inner.lock().expect("hazkey lock");
            guard.sessions.entry(session_id).or_default();
            if guard.active_session != Some(session_id) {
                guard.active_session = Some(session_id);
                true
            } else {
                false
            }
        };
        if switched {
            let _ = self.send_req(request_envelope::Payload::NewComposingText(
                commands::NewComposingText {},
            ))?;
        }
        Ok(())
    }

    fn update_context(&self, state: &SessionState, append_text: &str) {
        let base = state.surrounding_text.as_deref().unwrap_or("");
        let context = format!("{base}{append_text}");
        let anchor = (state.surrounding_cursor as i32).saturating_add(append_text.len() as i32);
        let _ = self.send_req(request_envelope::Payload::SetContext(commands::SetContext {
            context,
            anchor,
        }));
    }

    fn get_composing_string(&self, char_type: commands::get_composing_string::CharType, current_preedit: &str) -> Result<String> {
        let resp = self.send_req(request_envelope::Payload::GetComposingString(
            commands::GetComposingString {
                char_type: char_type as i32,
                current_preedit: current_preedit.to_string(),
            },
        ))?;
        match resp.payload {
            Some(response_envelope::Payload::Text(t)) => Ok(t),
            _ => Ok(String::new()),
        }
    }

    fn get_hiragana_with_cursor(&self) -> Option<(String, String, String)> {
        let resp = self
            .send_req(request_envelope::Payload::GetHiraganaWithCursor(
                commands::GetHiraganaWithCursor {},
            ))
            .ok()?;
        match resp.payload {
            Some(response_envelope::Payload::TextWithCursor(twc)) => {
                Some((twc.before_cursosr, twc.on_cursor, twc.after_cursor))
            }
            _ => None,
        }
    }

    fn clear_hazkey_custom(state: &mut SessionState) {
        state.aux_up_text = None;
        state.aux_down_text = None;
        if let Some(obj) = state.custom_data.as_object_mut() {
            obj.remove("hazkey_live_index");
        }
    }

    fn set_meta(&self, session_id: u64, meta: HazkeySessionMeta) {
        self.inner
            .lock()
            .expect("hazkey lock")
            .sessions
            .insert(session_id, meta);
    }

    fn get_meta(&self, session_id: u64) -> HazkeySessionMeta {
        self.inner
            .lock()
            .expect("hazkey lock")
            .sessions
            .get(&session_id)
            .cloned()
            .unwrap_or_default()
    }

    fn apply_candidates_into_state(
        &self,
        session_id: u64,
        state: &mut SessionState,
        is_suggest: bool,
    ) -> Result<()> {
        let hiragana = self.get_composing_string(
            commands::get_composing_string::CharType::Hiragana,
            &state.preedit.text,
        )?;
        if hiragana.is_empty() {
            self.set_meta(session_id, HazkeySessionMeta::default());
            Self::clear_hazkey_custom(state);
            state.clear_composition();
            return Ok(());
        }

        let resp = self.send_req(request_envelope::Payload::GetCandidates(
            commands::GetCandidates { is_suggest },
        ))?;
        let res = match resp.payload {
            Some(response_envelope::Payload::Candidates(c)) => c,
            _ => commands::CandidatesResult::default(),
        };

        let mut items = Vec::with_capacity(res.candidates.len());
        let mut sub_hiragana = Vec::with_capacity(res.candidates.len());
        for (idx, c) in res.candidates.iter().enumerate() {
            items.push(Candidate {
                text: c.text.clone(),
                reading: hiragana.clone(),
                comment: if c.sub_hiragana.is_empty() {
                    None
                } else {
                    Some(format!("+{}", c.sub_hiragana))
                },
                source: "hazkey".to_string(),
                score: 1.0 - (idx as f32 * 0.001),
                id: Some(idx as i32),
            });
            sub_hiragana.push(c.sub_hiragana.clone());
        }

        let default_ps = self.inner.lock().expect("hazkey lock").default_page_size;
        let ps = if res.page_size > 0 {
            (res.page_size as usize).clamp(1, 9)
        } else {
            default_ps as usize
        };
        state.page_size = ps;

        let display_text = if !res.live_text.is_empty() {
            res.live_text.clone()
        } else {
            hiragana.clone()
        };

        state.segments = vec![Segment {
            reading: hiragana.clone(),
            start_byte: 0,
            end_byte: display_text.len(),
            locked: false,
        }];
        state.active_segment = 0;

        if is_suggest {
            state.phase = SessionPhase::Composing;
            state.preedit = PreeditBuffer {
                raw: String::new(),
                text: display_text.clone(),
                cursor_char: display_text.chars().count(),
            };
            state.preedit_spans = Some(vec![StyledSpan {
                text: display_text.clone(),
                highlight: false,
                underline: true,
            }]);
            state.preedit_cursor_byte = Some(display_text.len());
            state.segment_candidates = if items.is_empty() || res.page_size <= 0 {
                Vec::new()
            } else {
                vec![items]
            };
            state.selected_candidate = if state.segment_candidates.is_empty() {
                Vec::new()
            } else {
                vec![0]
            };
            state.candidate_paging = Some(CandidatePagingInfo {
                total_count: None,
                page_offset: 0,
                has_prev: None,
                has_next: None,
                footer_label: None,
                unfocused: true,
                selection_labels: Vec::new(),
                numbered: Some(true),
            });
            let hira_cursor = self.get_hiragana_with_cursor();
            state.aux_up_text = hira_cursor.and_then(|(b, o, a)| {
                let combined = if o.is_empty() {
                    format!("{b}{a}")
                } else {
                    format!("{b}[{o}]{a}")
                };
                if combined.is_empty() { None } else { Some(combined) }
            });
            state.aux_down_text = if state.mode == InputMode::Direct && !state.preedit.text.is_empty() {
                Some("[Direct Input]".to_string())
            } else if !state.segment_candidates.is_empty() {
                Some("[Press Tab to Select]".to_string())
            } else {
                None
            };
            if let Some(obj) = state.custom_data.as_object_mut() {
                obj.insert("hazkey_live_index".into(), json!(res.live_text_index));
            }
        } else {
            state.phase = SessionPhase::Converting;
            state.segment_candidates = if items.is_empty() {
                vec![vec![Candidate {
                    text: hiragana.clone(),
                    reading: hiragana.clone(),
                    comment: None,
                    source: "hazkey".into(),
                    score: 1.0,
                    id: Some(0),
                }]]
            } else {
                vec![items]
            };
            state.selected_candidate = vec![0];
            state.candidate_paging = Some(CandidatePagingInfo {
                total_count: None,
                page_offset: 0,
                has_prev: None,
                has_next: None,
                footer_label: None,
                unfocused: false,
                selection_labels: Vec::new(),
                numbered: Some(true),
            });
            if sub_hiragana.is_empty() {
                sub_hiragana.push(String::new());
            }
            self.set_meta(
                session_id,
                HazkeySessionMeta {
                    is_direct_conversion: false,
                    live_text_index: -1,
                    sub_hiragana: sub_hiragana.clone(),
                },
            );
            Self::update_converting_preview(state, &sub_hiragana);
            return Ok(());
        }

        self.set_meta(
            session_id,
            HazkeySessionMeta {
                is_direct_conversion: false,
                live_text_index: res.live_text_index,
                sub_hiragana,
            },
        );
        Ok(())
    }

    fn update_converting_preview(state: &mut SessionState, sub_hiragana: &[String]) {
        let Some(cands) = state.segment_candidates.first() else {
            return;
        };
        if cands.is_empty() {
            return;
        }
        let idx = (*state.selected_candidate.first().unwrap_or(&0)).min(cands.len() - 1);
        let chosen = &cands[idx];
        let sub = sub_hiragana.get(idx).map(|s| s.as_str()).unwrap_or("");

        let mut spans = vec![StyledSpan {
            text: chosen.text.clone(),
            highlight: true,
            underline: false,
        }];
        let mut full_text = chosen.text.clone();
        if !sub.is_empty() {
            spans.push(StyledSpan {
                text: sub.to_string(),
                highlight: false,
                underline: true,
            });
            full_text.push_str(sub);
        }

        state.preedit = PreeditBuffer {
            raw: String::new(),
            text: full_text.clone(),
            cursor_char: full_text.chars().count(),
        };
        state.preedit_spans = Some(spans);
        state.preedit_cursor_byte = Some(full_text.len());
        state.aux_up_text = Some(format!("[{}/{}]", idx + 1, cands.len()));
        state.aux_down_text = None;
    }

    fn commit_current_and_reset(
        &self,
        session_id: u64,
        state: &mut SessionState,
        append_ctx: &str,
    ) -> Result<Option<String>> {
        let meta = self.get_meta(session_id);
        let commit_text = match state.phase {
            SessionPhase::Idle => None,
            SessionPhase::Composing => {
                let text = state.preedit.text.clone();
                if meta.live_text_index >= 0 {
                    let _ = self.send_req(request_envelope::Payload::PrefixComplete(
                        commands::PrefixComplete {
                            index: meta.live_text_index,
                        },
                    ));
                }
                let _ = self.send_req(request_envelope::Payload::NewComposingText(
                    commands::NewComposingText {},
                ));
                state.clear_composition();
                Self::clear_hazkey_custom(state);
                self.set_meta(session_id, HazkeySessionMeta::default());
                if text.is_empty() { None } else { Some(text) }
            }
            SessionPhase::Converting => {
                let text = state
                    .segment_candidates
                    .first()
                    .and_then(|c| {
                        let idx = *state.selected_candidate.first().unwrap_or(&0);
                        c.get(idx).map(|cand| cand.text.clone())
                    })
                    .unwrap_or_else(|| state.preedit.text.clone());
                let idx = *state.selected_candidate.first().unwrap_or(&0);
                self.update_context(state, &format!("{append_ctx}{text}"));
                let _ = self.send_req(request_envelope::Payload::PrefixComplete(
                    commands::PrefixComplete { index: idx as i32 },
                ));
                let _ = self.send_req(request_envelope::Payload::NewComposingText(
                    commands::NewComposingText {},
                ));
                state.clear_composition();
                Self::clear_hazkey_custom(state);
                self.set_meta(session_id, HazkeySessionMeta::default());
                if text.is_empty() { None } else { Some(text) }
            }
        };
        Ok(commit_text)
    }

    pub fn handle_intent(
        &self,
        session_id: u64,
        state: &mut SessionState,
        intent: &Intent,
    ) -> Result<SessionIntentOutcome> {
        state.epoch += 1;
        self.ensure_active_session(session_id)?;

        match intent {
            Intent::NoOp => Ok(SessionIntentOutcome {
                consumed: true,
                commit_text: None,
                deletion_range: None,
            }),
            Intent::ImeOn => {
                if state.mode == InputMode::Direct {
                    state.mode = InputMode::Hiragana;
                    let _ = self.send_req(request_envelope::Payload::NewComposingText(
                        commands::NewComposingText {},
                    ));
                    state.clear_composition();
                    Self::clear_hazkey_custom(state);
                    self.set_meta(session_id, HazkeySessionMeta::default());
                }
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text: None,
                    deletion_range: None,
                })
            }
            Intent::ImeOff => {
                let commit_text = self.commit_current_and_reset(session_id, state, "")?;
                state.mode = InputMode::Direct;
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text,
                    deletion_range: None,
                })
            }
            Intent::ImeToggle => {
                if state.mode == InputMode::Direct {
                    state.mode = InputMode::Hiragana;
                    let _ = self.send_req(request_envelope::Payload::NewComposingText(
                        commands::NewComposingText {},
                    ));
                    state.clear_composition();
                    Self::clear_hazkey_custom(state);
                    self.set_meta(session_id, HazkeySessionMeta::default());
                    Ok(SessionIntentOutcome {
                        consumed: true,
                        commit_text: None,
                        deletion_range: None,
                    })
                } else {
                    let commit_text = self.commit_current_and_reset(session_id, state, "")?;
                    state.mode = InputMode::Direct;
                    Ok(SessionIntentOutcome {
                        consumed: true,
                        commit_text,
                        deletion_range: None,
                    })
                }
            }
            Intent::SetMode { mode } => {
                let commit_text = if *mode == InputMode::Direct {
                    self.commit_current_and_reset(session_id, state, "")?
                } else {
                    None
                };
                state.mode = mode.clone();
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text,
                    deletion_range: None,
                })
            }
            Intent::SetCustomState { data } => {
                if let (Some(dst), Some(src)) = (state.custom_data.as_object_mut(), data.as_object())
                {
                    for (k, v) in src {
                        dst.insert(k.clone(), v.clone());
                    }
                } else {
                    state.custom_data = data.clone();
                }
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text: None,
                    deletion_range: None,
                })
            }
            Intent::CommitText { text } => Ok(SessionIntentOutcome {
                consumed: true,
                commit_text: Some(text.clone()),
                deletion_range: None,
            }),
            Intent::InsertSpace { halfwidth } => {
                if state.phase == SessionPhase::Idle {
                    if *halfwidth {
                        return Ok(SessionIntentOutcome {
                            consumed: true,
                            commit_text: Some(" ".to_string()),
                            deletion_range: None,
                        });
                    }
                    self.send_req(request_envelope::Payload::InputChar(commands::InputChar {
                        text: " ".to_string(),
                    }))?;
                    let sp = self.get_composing_string(
                        commands::get_composing_string::CharType::Hiragana,
                        "",
                    )?;
                    let _ = self.send_req(request_envelope::Payload::NewComposingText(
                        commands::NewComposingText {},
                    ));
                    return Ok(SessionIntentOutcome {
                        consumed: true,
                        commit_text: Some(if sp.is_empty() { " ".into() } else { sp }),
                        deletion_range: None,
                    });
                }
                if state.phase == SessionPhase::Composing {
                    self.apply_candidates_into_state(session_id, state, false)?;
                }
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text: None,
                    deletion_range: None,
                })
            }
            Intent::InputChar { text } => {
                let meta = self.get_meta(session_id);
                let mut auto_commit = None;
                if state.phase == SessionPhase::Converting || meta.is_direct_conversion {
                    auto_commit = self.commit_current_and_reset(session_id, state, "")?;
                }
                self.update_context(state, "");
                self.send_req(request_envelope::Payload::InputChar(commands::InputChar {
                    text: text.clone(),
                }))?;
                self.apply_candidates_into_state(session_id, state, true)?;
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text: auto_commit,
                    deletion_range: None,
                })
            }
            Intent::RawKey { key } => {
                if key.is_release {
                    return Ok(SessionIntentOutcome {
                        consumed: false,
                        commit_text: None,
                        deletion_range: None,
                    });
                }
                if !key.utf8.is_empty() {
                    return self.handle_intent(
                        session_id,
                        state,
                        &Intent::InputChar {
                            text: key.utf8.clone(),
                        },
                    );
                }
                Ok(SessionIntentOutcome {
                    consumed: false,
                    commit_text: None,
                    deletion_range: None,
                })
            }
            Intent::Backspace => {
                if state.phase == SessionPhase::Converting {
                    self.apply_candidates_into_state(session_id, state, true)?;
                } else {
                    self.send_req(request_envelope::Payload::DeleteLeft(commands::DeleteLeft {}))?;
                    self.apply_candidates_into_state(session_id, state, true)?;
                }
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text: None,
                    deletion_range: None,
                })
            }
            Intent::Delete => {
                self.send_req(request_envelope::Payload::DeleteRight(commands::DeleteRight {}))?;
                self.apply_candidates_into_state(session_id, state, true)?;
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text: None,
                    deletion_range: None,
                })
            }
            Intent::MoveCursor { delta } => {
                self.send_req(request_envelope::Payload::MoveCursor(commands::MoveCursor {
                    offset: *delta,
                }))?;
                self.apply_candidates_into_state(session_id, state, true)?;
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text: None,
                    deletion_range: None,
                })
            }
            Intent::CursorHome | Intent::CursorEnd => {
                let offset = if matches!(intent, Intent::CursorHome) {
                    -1000
                } else {
                    1000
                };
                self.send_req(request_envelope::Payload::MoveCursor(commands::MoveCursor {
                    offset,
                }))?;
                self.apply_candidates_into_state(session_id, state, true)?;
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text: None,
                    deletion_range: None,
                })
            }
            Intent::StartConvert => {
                if state.preedit.text.is_empty() && state.segments.is_empty() {
                    return Ok(SessionIntentOutcome {
                        consumed: true,
                        commit_text: None,
                        deletion_range: None,
                    });
                }
                self.apply_candidates_into_state(session_id, state, false)?;
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text: None,
                    deletion_range: None,
                })
            }
            Intent::PredictAndConvert => {
                if state.phase == SessionPhase::Composing
                    && let Some(cands) = state.segment_candidates.first()
                    && !cands.is_empty()
                {
                    state.phase = SessionPhase::Converting;
                    state.selected_candidate = vec![0];
                    state.candidate_paging = Some(CandidatePagingInfo {
                        total_count: None,
                        page_offset: 0,
                        has_prev: None,
                        has_next: None,
                        footer_label: None,
                        unfocused: false,
                        selection_labels: Vec::new(),
                        numbered: Some(true),
                    });
                    let meta = self.get_meta(session_id);
                    Self::update_converting_preview(state, &meta.sub_hiragana);
                } else {
                    self.apply_candidates_into_state(session_id, state, false)?;
                }
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text: None,
                    deletion_range: None,
                })
            }
            Intent::NextCandidate => {
                if state.phase != SessionPhase::Converting {
                    return self.handle_intent(session_id, state, &Intent::PredictAndConvert);
                }
                let meta = self.get_meta(session_id);
                if let Some(cands) = state.segment_candidates.first()
                    && !cands.is_empty()
                {
                    let len = cands.len();
                    let sel = &mut state.selected_candidate[0];
                    *sel = (*sel + 1) % len;
                    Self::update_converting_preview(state, &meta.sub_hiragana);
                }
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text: None,
                    deletion_range: None,
                })
            }
            Intent::PrevCandidate => {
                if state.phase != SessionPhase::Converting {
                    return self.handle_intent(session_id, state, &Intent::PredictAndConvert);
                }
                let meta = self.get_meta(session_id);
                if let Some(cands) = state.segment_candidates.first()
                    && !cands.is_empty()
                {
                    let len = cands.len();
                    let sel = &mut state.selected_candidate[0];
                    *sel = if *sel == 0 { len - 1 } else { *sel - 1 };
                    Self::update_converting_preview(state, &meta.sub_hiragana);
                }
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text: None,
                    deletion_range: None,
                })
            }
            Intent::NextPage | Intent::PrevPage => {
                if state.phase == SessionPhase::Converting
                    && let Some(cands) = state.segment_candidates.first()
                    && !cands.is_empty()
                {
                    let meta = self.get_meta(session_id);
                    let len = cands.len();
                    let ps = state.page_size.max(1);
                    let cur = state.selected_candidate[0];
                    let next_idx = if matches!(intent, Intent::NextPage) {
                        let next = ((cur / ps) + 1) * ps;
                        if next < len { next } else { 0 }
                    } else {
                        let page_start = (cur / ps) * ps;
                        if page_start >= ps {
                            page_start - ps
                        } else {
                            ((len - 1) / ps) * ps
                        }
                    };
                    state.selected_candidate[0] = next_idx;
                    Self::update_converting_preview(state, &meta.sub_hiragana);
                }
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text: None,
                    deletion_range: None,
                })
            }
            Intent::SelectPageCandidate { page_index } => {
                let meta = self.get_meta(session_id);
                if let Some(cands) = state.segment_candidates.first()
                    && !cands.is_empty()
                {
                    let cur = *state.selected_candidate.first().unwrap_or(&0);
                    let ps = state.page_size.max(1);
                    let page_start = if state.phase == SessionPhase::Converting {
                        (cur / ps) * ps
                    } else {
                        0
                    };
                    let target = page_start + *page_index;
                    if target < cands.len() {
                        state.phase = SessionPhase::Converting;
                        state.selected_candidate = vec![target];
                        Self::update_converting_preview(state, &meta.sub_hiragana);
                    }
                }
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text: None,
                    deletion_range: None,
                })
            }
            Intent::SelectCandidate { .. }
            | Intent::SelectCandidateById { .. } => {
                let meta = self.get_meta(session_id);
                let target = match intent {
                    Intent::SelectCandidate { index } => *index,
                    Intent::SelectCandidateById { id } => (*id).max(0) as usize,
                    _ => 0,
                };
                if let Some(cands) = state.segment_candidates.first()
                    && target < cands.len()
                {
                    state.phase = SessionPhase::Converting;
                    state.selected_candidate = vec![target];
                    Self::update_converting_preview(state, &meta.sub_hiragana);
                }
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text: None,
                    deletion_range: None,
                })
            }
            Intent::CommitAll | Intent::CommitFirstSegment => {
                if state.phase == SessionPhase::Converting {
                    let meta = self.get_meta(session_id);
                    let idx = *state.selected_candidate.first().unwrap_or(&0);
                    let cand_text = state
                        .segment_candidates
                        .first()
                        .and_then(|c| c.get(idx).map(|x| x.text.clone()))
                        .unwrap_or_else(|| state.preedit.text.clone());
                    let sub = meta
                        .sub_hiragana
                        .get(idx)
                        .map(|s| s.as_str())
                        .unwrap_or("");

                    self.update_context(state, &cand_text);
                    self.send_req(request_envelope::Payload::PrefixComplete(
                        commands::PrefixComplete { index: idx as i32 },
                    ))?;

                    if !sub.is_empty() {
                        self.apply_candidates_into_state(session_id, state, false)?;
                    } else {
                        let _ = self.send_req(request_envelope::Payload::NewComposingText(
                            commands::NewComposingText {},
                        ));
                        state.clear_composition();
                        Self::clear_hazkey_custom(state);
                        self.set_meta(session_id, HazkeySessionMeta::default());
                    }
                    return Ok(SessionIntentOutcome {
                        consumed: true,
                        commit_text: if cand_text.is_empty() {
                            None
                        } else {
                            Some(cand_text)
                        },
                        deletion_range: None,
                    });
                }

                let commit_text = self.commit_current_and_reset(session_id, state, "")?;
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text,
                    deletion_range: None,
                })
            }
            Intent::CommitRaw => {
                let raw = self.get_composing_string(
                    commands::get_composing_string::CharType::Hiragana,
                    &state.preedit.text,
                )?;
                let commit_text = if raw.is_empty() {
                    let fallback = state.preedit.text.clone();
                    if fallback.is_empty() { None } else { Some(fallback) }
                } else {
                    Some(raw)
                };
                let _ = self.send_req(request_envelope::Payload::NewComposingText(
                    commands::NewComposingText {},
                ));
                state.clear_composition();
                Self::clear_hazkey_custom(state);
                self.set_meta(session_id, HazkeySessionMeta::default());
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text,
                    deletion_range: None,
                })
            }
            Intent::Cancel => {
                if state.phase == SessionPhase::Converting {
                    self.apply_candidates_into_state(session_id, state, true)?;
                } else {
                    let _ = self.send_req(request_envelope::Payload::NewComposingText(
                        commands::NewComposingText {},
                    ));
                    state.clear_composition();
                    Self::clear_hazkey_custom(state);
                    self.set_meta(session_id, HazkeySessionMeta::default());
                }
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text: None,
                    deletion_range: None,
                })
            }
            Intent::ClearAll => {
                let _ = self.send_req(request_envelope::Payload::NewComposingText(
                    commands::NewComposingText {},
                ));
                state.clear_composition();
                Self::clear_hazkey_custom(state);
                self.set_meta(session_id, HazkeySessionMeta::default());
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text: None,
                    deletion_range: None,
                })
            }
            Intent::Transliterate { target } => {
                let char_type = match target {
                    TranslitTarget::Hiragana => commands::get_composing_string::CharType::Hiragana,
                    TranslitTarget::Katakana => {
                        commands::get_composing_string::CharType::KatakanaFull
                    }
                    TranslitTarget::HalfKatakana => {
                        commands::get_composing_string::CharType::KatakanaHalf
                    }
                    TranslitTarget::FullAlpha => {
                        commands::get_composing_string::CharType::AlphabetFull
                    }
                    TranslitTarget::HalfAlpha => {
                        commands::get_composing_string::CharType::AlphabetHalf
                    }
                };
                let converted = self.get_composing_string(char_type, &state.preedit.text)?;
                state.phase = SessionPhase::Composing;
                state.preedit = PreeditBuffer {
                    raw: String::new(),
                    text: converted.clone(),
                    cursor_char: converted.chars().count(),
                };
                state.preedit_spans = Some(vec![StyledSpan {
                    text: converted.clone(),
                    highlight: true,
                    underline: false,
                }]);
                state.preedit_cursor_byte = Some(converted.len());
                state.segment_candidates.clear();
                state.selected_candidate.clear();
                state.candidate_paging = None;
                Self::clear_hazkey_custom(state);
                self.set_meta(
                    session_id,
                    HazkeySessionMeta {
                        is_direct_conversion: true,
                        live_text_index: -1,
                        sub_hiragana: Vec::new(),
                    },
                );
                Ok(SessionIntentOutcome {
                    consumed: true,
                    commit_text: None,
                    deletion_range: None,
                })
            }
            Intent::FocusFirstSegment
            | Intent::FocusLastSegment
            | Intent::MoveSegment { .. }
            | Intent::ResizeSegment { .. }
            | Intent::Undo
            | Intent::Reconvert => Ok(SessionIntentOutcome {
                consumed: true,
                commit_text: None,
                deletion_range: None,
            }),
            Intent::MergeAsyncCandidates { .. } => Ok(SessionIntentOutcome {
                consumed: false,
                commit_text: None,
                deletion_range: None,
            }),
        }
    }

    pub fn convert_segments_stateless(
        &self,
        segments: &[Segment],
    ) -> Result<Vec<Vec<Candidate>>> {
        if segments.is_empty() {
            return Ok(Vec::new());
        }
        self.inner.lock().expect("hazkey lock").active_session = Some(0xFFFF_FFFF_0000_0002u64);
        let mut all = Vec::with_capacity(segments.len());
        for seg in segments {
            let _ = self.send_req(request_envelope::Payload::NewComposingText(
                commands::NewComposingText {},
            ))?;
            self.send_req(request_envelope::Payload::InputChar(commands::InputChar {
                text: seg.reading.clone(),
            }))?;
            let resp = self.send_req(request_envelope::Payload::GetCandidates(
                commands::GetCandidates { is_suggest: false },
            ))?;
            let mut cands = Vec::new();
            if let Some(response_envelope::Payload::Candidates(res)) = resp.payload {
                for (i, c) in res.candidates.into_iter().enumerate() {
                    cands.push(Candidate {
                        text: c.text,
                        reading: seg.reading.clone(),
                        comment: if c.sub_hiragana.is_empty() {
                            None
                        } else {
                            Some(format!("+{}", c.sub_hiragana))
                        },
                        source: "hazkey".into(),
                        score: 1.0 - (i as f32 * 0.001),
                        id: Some(i as i32),
                    });
                }
            }
            if cands.is_empty() {
                cands.push(Candidate {
                    text: seg.reading.clone(),
                    reading: seg.reading.clone(),
                    comment: None,
                    source: "hazkey".into(),
                    score: 0.1,
                    id: Some(0),
                });
            }
            all.push(cands);
        }
        let _ = self.send_req(request_envelope::Payload::NewComposingText(
            commands::NewComposingText {},
        ));
        Ok(all)
    }

    /// Extract editable hiragana reading from Hazkey session for generic Correction plugins.
    pub fn extract_editable_reading(
        &self,
        session_id: u64,
        state: &SessionState,
    ) -> Result<Option<String>> {
        if state.preedit.text.is_empty()
            || state.mode == InputMode::Direct
            || state.preedit.text.is_ascii()
        {
            return Ok(None);
        }
        let reading = match self.get_hiragana_with_cursor() {
            Some((b, o, a)) => format!("{b}{o}{a}"),
            None => self.get_composing_string(
                commands::get_composing_string::CharType::Hiragana,
                &state.preedit.text,
            )?,
        };
        if reading.is_empty() {
            return Ok(None);
        }
        let _ = self.send_req(request_envelope::Payload::NewComposingText(
            commands::NewComposingText {},
        ));
        self.set_meta(session_id, HazkeySessionMeta::default());
        Ok(Some(reading))
    }
}
