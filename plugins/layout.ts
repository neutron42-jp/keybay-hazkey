import type { HostContext, LayoutPlugin, RenderSnapshot, StateSnapshot } from '../../types/keybay';
import { buildPreeditRender, decideLayoutHint, getModeLabel } from 'keybay/shared/layout';

export const manifest = {
  id: 'hazkey.layout',
  name: 'Hazkey Standard Layout',
  version: '0.1.0',
  provides: ['layout'],
  configSchema: {
    plugin_id: 'hazkey.layout',
    display_name: 'Hazkey Layout (Live Conversion & Aux)',
    description: 'Reproduces Hazkey live conversion preedit, cursor hiragana AUX, [Press Tab to Select], and [1/N] counters',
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
        label: 'Show Cursor Hiragana Reading in AuxUp While Composing',
        spec: { kind: 'toggle', default: true },
      },
      {
        key: 'show_tab_to_select',
        label: 'Show [Press Tab to Select] Hint in AuxDown',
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
      const preeditRender = buildPreeditRender(state);
      const hasPreedit = preeditRender !== null;

      const items = state.segment_candidates[state.active_segment] || [];
      const curIdx = state.selected_candidate[state.active_segment] ?? 0;
      const paging = state.candidate_paging;

      let candidatesRender = null;
      if (items.length > 0) {
        const pageSize = state.page_size || 9;
        const labels = items.map((_, i) => `${(i % pageSize) + 1}. `);
        candidatesRender = {
          items,
          cursor_index: paging?.unfocused ? null : curIdx,
          page_size: pageSize,
          layout_hint: decideLayoutHint(layoutMode, items),
          selection_labels: labels,
          total_count: null,
          page_offset: 0,
          has_prev: null,
          has_next: null,
        };
      }

      const custom = (state.custom_data || {}) as Record<string, unknown>;
      const candCounter = typeof custom.hazkey_cand_counter === 'string' ? custom.hazkey_cand_counter : null;
      const hiraParts = Array.isArray(custom.hazkey_hiragana_cursor)
        ? (custom.hazkey_hiragana_cursor as string[])
        : null;
      const hasTabHint = custom.hazkey_tab_hint === true;

      let auxUp: string | null = null;
      let auxDown: string | null = null;
      let auxAutoHideMs = 0;

      if (candCounter) {
        auxUp = candCounter;
      } else if (state.phase === 'Composing' && showHiraAux && hiraParts && hiraParts.length === 3) {
        const [before, onCur, after] = hiraParts;
        const hiraCombined = onCur ? `${before}[${onCur}]${after}` : `${before}${after}`;
        if (hiraCombined.length > 0) {
          auxUp = hiraCombined;
        }
      } else if (showModePopup && state.mode_changed && !hasPreedit) {
        auxUp = getModeLabel(state.mode);
        auxAutoHideMs = modePopupMs;
      }

      if (state.mode === 'Direct' && hasPreedit) {
        auxDown = '[Direct Input]';
      } else if (state.phase === 'Composing' && showTabHint && hasTabHint && items.length > 0) {
        auxDown = '[Press Tab to Select]';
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
