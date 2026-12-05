import type {
  CandidateListRender,
  HostContext,
  LayoutPlugin,
  RenderSnapshot,
  StateSnapshot,
} from '../../types/keybay';
import {
  buildCandidateLabels,
  buildPreeditRender,
  decideLayoutHint,
  formatCandidateCounter,
  formatReadingPreview,
  getModeLabel,
} from 'keybay/shared/layout';

export const manifest = {
  id: 'hazkey.layout',
  name: 'Hazkey Standard Layout',
  version: '0.1.0',
  provides: ['layout'],
  configSchema: {
    plugin_id: 'hazkey.layout',
    display_name: 'Hazkey Layout (Live Reading & Tab Hint)',
    description:
      'Shows composing hiragana/reading bar in AuxUp, [Press Tab to Select] in AuxDown, numbered vertical candidates, and [N/Total] counters',
    fields: [
      {
        key: 'layout_mode',
        label: 'Candidate List Orientation',
        spec: {
          kind: 'select',
          options: [
            { value: 'vertical', label: 'Vertical (fcitx5-hazkey default)' },
            { value: 'horizontal', label: 'Horizontal' },
            { value: 'auto', label: 'Auto (Vertical when annotated or long)' },
          ],
          default: 'vertical',
        },
      },
      {
        key: 'preedit_mode',
        label: 'Preedit Display Target',
        spec: {
          kind: 'select',
          options: [
            { value: 'inline', label: 'Inline in Application (ClientPreedit)' },
            { value: 'popup', label: 'Input Panel Popup (Preedit)' },
          ],
          default: 'inline',
        },
      },
      {
        key: 'show_hiragana_aux',
        label: 'Show Cursor Reading Bar in AuxUp While Composing',
        spec: { kind: 'toggle', default: true },
      },
      {
        key: 'show_tab_to_select',
        label: 'Show Selection Prompt Hint in AuxDown While Composing',
        spec: { kind: 'toggle', default: true },
      },
      {
        key: 'show_mode_popup',
        label: 'Show Mode Indicator at Cursor on IME On/Off',
        spec: { kind: 'toggle', default: true },
      },
      {
        key: 'mode_popup_ms',
        label: 'Mode Popup Duration (ms)',
        spec: { kind: 'int_range', min: 300, max: 5000, step: 100, default: 1200 },
      },
    ],
  },
};

export function apply(ctx: HostContext): LayoutPlugin {
  const layoutMode = String(ctx.config.layout_mode ?? 'vertical');
  const preeditMode = String(ctx.config.preedit_mode ?? 'inline');
  const showHiraAux = ctx.config.show_hiragana_aux !== false;
  const showTabHint = ctx.config.show_tab_to_select !== false;
  const showModePopup = ctx.config.show_mode_popup !== false;
  const modePopupMs = Math.max(300, Math.min(5000, Number(ctx.config.mode_popup_ms ?? 1200)));

  return {
    render(state: StateSnapshot): RenderSnapshot {
      const preeditRender = buildPreeditRender(state, { showSegmentFallback: true });
      const hasPreedit = preeditRender !== null;

      const items = state.segment_candidates[state.active_segment] || [];
      const curIdx = state.selected_candidate[state.active_segment] ?? 0;
      const paging = state.candidate_paging;
      const pageSize = Math.max(1, Math.min(9, state.page_size || 9));

      let candidatesRender: CandidateListRender | null = null;
      if (items.length > 0) {
        candidatesRender = {
          items,
          cursor_index: paging?.unfocused ? null : curIdx,
          page_size: pageSize,
          layout_hint: decideLayoutHint(layoutMode, items),
          selection_labels: buildCandidateLabels(items.length, pageSize, 'numbers', state, false),
          total_count: paging?.total_count ?? null,
          page_offset: paging?.page_offset ?? 0,
          has_prev: paging?.has_prev ?? null,
          has_next: paging?.has_next ?? null,
        };
      }

      let auxUp: string | null = null;
      let auxDown: string | null = null;
      let auxAutoHideMs = 0;

      if (state.phase === 'Converting') {
        const counter = formatCandidateCounter(state);
        if (counter) {
          auxUp = `[${counter}]`;
        } else if (paging?.footer_label) {
          auxUp = `[${paging.footer_label}]`;
        }
      } else if (state.phase === 'Composing' && showHiraAux) {
        auxUp = formatReadingPreview(state);
      } else if (showModePopup && !hasPreedit && ((state.mode_popup_ms ?? 0) > 0 || state.mode_changed)) {
        auxUp = getModeLabel(state.mode);
        auxAutoHideMs = (state.mode_popup_ms && state.mode_popup_ms > 0) ? state.mode_popup_ms : modePopupMs;
      }

      if (state.mode === 'Direct' && hasPreedit) {
        auxDown = '[Direct Input]';
      } else if (state.phase === 'Composing' && showTabHint && items.length > 0) {
        auxDown = `[${state.prompt_hint ?? 'Press Tab to Select'}]`;
      }

      return {
        consumed: true,
        client_preedit: preeditMode === 'inline' ? preeditRender : null,
        popup_preedit: preeditMode === 'popup' ? preeditRender : null,
        aux_up: auxUp,
        aux_down: auxDown,
        aux_auto_hide_ms: auxAutoHideMs,
        candidates: candidatesRender,
        epoch: state.epoch,
      };
    },
  };
}
