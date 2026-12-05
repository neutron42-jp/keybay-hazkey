import type { HostContext, LayoutPlugin, RenderSnapshot, StateSnapshot } from '../../types/keybay';
import { renderStandardLayout } from 'keybay/shared/layout';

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
      return renderStandardLayout(state, {
        layoutMode,
        preeditMode,
        labelStyle: 'backend',
        showAuxUp: state.phase === 'Converting' || showHiraAux,
        showAuxDown: showTabHint || state.mode === 'Direct',
        showModePopup,
        fallbackPopupMs: modePopupMs,
        showSegmentFallback: true,
        pagedHeader: true,
      });
    },
  };
}
