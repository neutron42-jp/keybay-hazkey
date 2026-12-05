# Keybay Hazkey + Zenzai Module

Standalone Hazkey + Zenzai neural conversion module repository for **Keybay** connecting to `hazkey-server`, featuring live conversion, prediction, prefix completion, Zenzai settings UI integration, and customizable Keymap/Layout slots.

## Import into Keybay

```bash
keybayctl import https://github.com/neutron42-jp/keybay-hazkey.git
# or from local directory:
keybayctl import ~/dev/keybay/modules/hazkey
```

## Provides
- `hazkey.preedit` — `hazkey-server` composing & live-conversion buffer
- `hazkey.segmenter` — `hazkey-server` prefix / sub-hiragana splitting
- `hazkey.converter` — Full `hazkey-server` + Zenzai neural ranking & profile configuration
- `hazkey.keymap` — Customizable keybindings separated cleanly from Hazkey backend
- `hazkey.layout` — Live conversion preedit, cursor hiragana AUX, `[Press Tab to Select]`, `[1/N]` counter, and cursor mode popup
