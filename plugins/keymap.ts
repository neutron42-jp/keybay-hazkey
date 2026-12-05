import type { HostContext, KeymapAction, KeymapPlugin, RawKeyEvent, StateSnapshot } from '../../types/keybay';
import {
  createModifierTracker,
  handleGlobalImeBindings,
  matchesCombo,
  parseComboList,
} from 'keybay/shared/keymap';

export const manifest = {
  id: 'hazkey.keymap',
  name: 'Hazkey Configurable Keymap',
  version: '0.1.0',
  provides: ['keymap'],
  configSchema: {
    plugin_id: 'hazkey.keymap',
    display_name: 'Hazkey Keymap',
    description: 'Separates Hazkey keybindings cleanly from hazkey-server conversion (Space/Henkan convert, Tab focus suggestion, Alt/1-9 quick commit, F6-F10 / Ctrl+U..T transliteration)',
    fields: [
      {
        key: 'shift_tap_action',
        label: 'Shift Single-Tap Action',
        spec: {
          kind: 'select',
          options: [
            { value: 'none', label: 'Disabled' },
            { value: 'ime_toggle', label: 'IME On / Off Toggle' },
            { value: 'ime_on', label: 'IME On' },
            { value: 'ime_off', label: 'IME Off' },
          ],
          default: 'none',
        },
      },
      { key: 'shift_tap_max_ms', label: 'Shift Tap Window (ms)', spec: { kind: 'int_range', min: 80, max: 600, step: 10, default: 250 } },
      { key: 'sands', label: 'SandS (Hold Space as Shift)', spec: { kind: 'toggle', default: false } },
      {
        key: 'label_select_keys',
        label: 'Direct Candidate Commit Keys',
        spec: {
          kind: 'select',
          options: [
            { value: 'numbers_and_alt', label: '1-9 while converting & Alt+1-9' },
            { value: 'alt_only', label: 'Alt+1-9 only' },
            { value: 'off', label: 'Disabled' },
          ],
          default: 'numbers_and_alt',
        },
      },
      { key: 'ime_on', label: 'IME On', spec: { kind: 'keybind', default: 'Henkan, Hiragana, Kanji' } },
      { key: 'ime_off', label: 'IME Off', spec: { kind: 'keybind', default: 'Muhenkan, Eisu_toggle' } },
      { key: 'ime_toggle', label: 'IME On / Off Toggle', spec: { kind: 'keybind', default: 'Zenkaku_Hankaku, Ctrl+Space' } },
      { key: 'convert', label: 'Start Full Conversion', spec: { kind: 'keybind', default: 'Space, Henkan' } },
      { key: 'focus_suggestions', label: 'Focus Suggestion List', spec: { kind: 'keybind', default: 'Tab, Down' } },
      { key: 'commit', label: 'Commit', spec: { kind: 'keybind', default: 'Return, Ctrl+m' } },
      { key: 'next_candidate', label: 'Next Candidate', spec: { kind: 'keybind', default: 'Space, Tab, Down' } },
      { key: 'prev_candidate', label: 'Previous Candidate', spec: { kind: 'keybind', default: 'Shift+Space, Shift+Tab, Up' } },
      { key: 'next_page', label: 'Next Candidate Page', spec: { kind: 'keybind', default: 'Right, Page_Down' } },
      { key: 'prev_page', label: 'Previous Candidate Page', spec: { kind: 'keybind', default: 'Left, Page_Up' } },
      { key: 'cursor_left', label: 'Move Preedit Cursor Left', spec: { kind: 'keybind', default: 'Left' } },
      { key: 'cursor_right', label: 'Move Preedit Cursor Right', spec: { kind: 'keybind', default: 'Right' } },
      { key: 'backspace', label: 'Backspace', spec: { kind: 'keybind', default: 'BackSpace' } },
      { key: 'delete', label: 'Delete', spec: { kind: 'keybind', default: 'Delete' } },
      { key: 'cancel', label: 'Cancel Conversion / Clear', spec: { kind: 'keybind', default: 'Escape' } },
      { key: 'convert_to_hiragana', label: 'To Hiragana', spec: { kind: 'keybind', default: 'F6, Ctrl+u' } },
      { key: 'convert_to_katakana', label: 'To Fullwidth Katakana', spec: { kind: 'keybind', default: 'F7, Ctrl+i' } },
      { key: 'convert_to_half_katakana', label: 'To Halfwidth Katakana', spec: { kind: 'keybind', default: 'F8, Ctrl+o' } },
      { key: 'convert_to_full_alpha', label: 'To Fullwidth Alphanumeric', spec: { kind: 'keybind', default: 'F9, Ctrl+p' } },
      { key: 'convert_to_half_alpha', label: 'To Halfwidth Alphanumeric', spec: { kind: 'keybind', default: 'F10, Ctrl+t' } },
    ],
  },
};

export function apply(ctx: HostContext): KeymapPlugin {
  const cfg = ctx.config;
  const labelMode = String(cfg.label_select_keys ?? 'numbers_and_alt');
  const tracker = createModifierTracker(
    String(cfg.shift_tap_action ?? 'none'),
    Number(cfg.shift_tap_max_ms ?? 250),
    cfg.sands === true,
  );
  ctx.effect(() => tracker.reset());

  const b = {
    imeOn: parseComboList(cfg.ime_on ?? 'Henkan, Hiragana, Kanji'),
    imeOff: parseComboList(cfg.ime_off ?? 'Muhenkan, Eisu_toggle'),
    imeToggle: parseComboList(cfg.ime_toggle ?? 'Zenkaku_Hankaku, Ctrl+Space'),
    convert: parseComboList(cfg.convert ?? 'Space, Henkan'),
    focusSuggestions: parseComboList(cfg.focus_suggestions ?? 'Tab, Down'),
    commit: parseComboList(cfg.commit ?? 'Return, Ctrl+m'),
    nextCandidate: parseComboList(cfg.next_candidate ?? 'Space, Tab, Down'),
    prevCandidate: parseComboList(cfg.prev_candidate ?? 'Shift+Space, Shift+Tab, Up'),
    nextPage: parseComboList(cfg.next_page ?? 'Right, Page_Down'),
    prevPage: parseComboList(cfg.prev_page ?? 'Left, Page_Up'),
    cursorLeft: parseComboList(cfg.cursor_left ?? 'Left'),
    cursorRight: parseComboList(cfg.cursor_right ?? 'Right'),
    backspace: parseComboList(cfg.backspace ?? 'BackSpace'),
    del: parseComboList(cfg.delete ?? 'Delete'),
    cancel: parseComboList(cfg.cancel ?? 'Escape'),
    toHiragana: parseComboList(cfg.convert_to_hiragana ?? 'F6, Ctrl+u'),
    toKatakana: parseComboList(cfg.convert_to_katakana ?? 'F7, Ctrl+i'),
    toHalfKatakana: parseComboList(cfg.convert_to_half_katakana ?? 'F8, Ctrl+o'),
    toFullAlpha: parseComboList(cfg.convert_to_full_alpha ?? 'F9, Ctrl+p'),
    toHalfAlpha: parseComboList(cfg.convert_to_half_alpha ?? 'F10, Ctrl+t'),
  };

  function resolveNumberKey(key: RawKeyEvent, inConverting: boolean): number {
    const alt = key.modifiers.alt && !key.modifiers.ctrl && !key.modifiers.super;
    if (alt && key.keysym >= 0x31 && key.keysym <= 0x39 && labelMode !== 'off') {
      return key.keysym - 0x31;
    }
    if (
      inConverting &&
      labelMode === 'numbers_and_alt' &&
      !key.modifiers.ctrl &&
      !key.modifiers.alt &&
      !key.modifiers.super &&
      key.utf8.length === 1 &&
      key.utf8 >= '1' &&
      key.utf8 <= '9'
    ) {
      return Number(key.utf8) - 1;
    }
    return -1;
  }

  function matchTable(
    key: RawKeyEvent,
    effectiveShift: boolean,
    rules: [typeof b.convert, Record<string, unknown>][],
  ): KeymapAction | null {
    for (const [combos, intent] of rules) {
      if (matchesCombo(key, combos, effectiveShift)) {
        return { type: 'Consumed', intents: [intent as never] };
      }
    }
    return null;
  }

  return {
    handleKey(key: RawKeyEvent, state: StateSnapshot): KeymapAction {
      const pre = tracker.process(key, b.imeOn, b.imeOff, b.imeToggle);
      if (pre.action) return pre.action;
      const effectiveShift = pre.effectiveShift;

      const globalIme = handleGlobalImeBindings(
        key,
        state,
        effectiveShift,
        b.imeOn,
        b.imeOff,
        b.imeToggle,
      );
      if (globalIme) return globalIme;

      if (state.mode === 'Direct') {
        return { type: 'PassThrough' };
      }

      const translitRules: [typeof b.convert, Record<string, unknown>][] = [
        [b.toHiragana, { type: 'Transliterate', target: 'Hiragana' }],
        [b.toKatakana, { type: 'Transliterate', target: 'Katakana' }],
        [b.toHalfKatakana, { type: 'Transliterate', target: 'HalfKatakana' }],
        [b.toFullAlpha, { type: 'Transliterate', target: 'FullAlpha' }],
        [b.toHalfAlpha, { type: 'Transliterate', target: 'HalfAlpha' }],
      ];

      if (state.phase === 'Converting') {
        const hit = matchTable(key, effectiveShift, [
          [b.commit, { type: 'CommitAll' }],
          [b.prevCandidate, { type: 'PrevCandidate' }],
          [b.nextCandidate, { type: 'NextCandidate' }],
          [b.nextPage, { type: 'NextPage' }],
          [b.prevPage, { type: 'PrevPage' }],
          ...translitRules,
        ]);
        if (hit) return hit;

        if (matchesCombo(key, b.cancel, effectiveShift) || matchesCombo(key, b.backspace, effectiveShift)) {
          return { type: 'Consumed', intents: [{ type: 'Cancel' }] };
        }
        const numIdx = resolveNumberKey(key, true);
        if (numIdx >= 0) {
          return {
            type: 'Consumed',
            intents: [
              { type: 'SelectPageCandidate', page_index: numIdx },
              { type: 'CommitAll' },
            ],
          };
        }
      }

      if (state.phase === 'Composing') {
        const hit = matchTable(key, effectiveShift, [
          [b.convert, { type: 'StartConvert' }],
          [b.focusSuggestions, { type: 'PredictAndConvert' }],
          [b.commit, { type: 'CommitAll' }],
          [b.backspace, { type: 'Backspace' }],
          [b.del, { type: 'Delete' }],
          [b.cancel, { type: 'Cancel' }],
          [b.cursorLeft, { type: 'MoveCursor', delta: -1 }],
          [b.cursorRight, { type: 'MoveCursor', delta: 1 }],
          ...translitRules,
        ]);
        if (hit) return hit;

        const altNumIdx = resolveNumberKey(key, false);
        if (altNumIdx >= 0) {
          return {
            type: 'Consumed',
            intents: [
              { type: 'SelectPageCandidate', page_index: altNumIdx },
              { type: 'CommitAll' },
            ],
          };
        }
      }

      if (state.phase === 'Idle') {
        if (key.keysym === 0x0020 && !key.modifiers.ctrl && !key.modifiers.alt && !key.modifiers.super) {
          return { type: 'Consumed', intents: [{ type: 'InsertSpace', halfwidth: effectiveShift }] };
        }
      }

      if (!key.modifiers.ctrl && !key.modifiers.alt && !key.modifiers.super && key.utf8 && key.utf8.length > 0) {
        const code = key.utf8.codePointAt(0) ?? 0;
        if (code >= 0x21 && code !== 0x7f) {
          const ch = effectiveShift && key.utf8.length === 1 ? key.utf8.toUpperCase() : key.utf8;
          return { type: 'Consumed', intents: [{ type: 'InputChar', text: ch }] };
        }
      }

      return { type: 'PassThrough' };
    },
  };
}
