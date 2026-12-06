# Keybay Hazkey + Zenzai Module

Standalone **Hazkey + Zenzai** neural kana-kanji conversion module for [Keybay](https://github.com/neutron42-jp/keybay-core) connecting to `hazkey-server`, with live conversion and hot-swappable **Keymap** / **Layout** slots.

## Requirements

- Running or socket-available `hazkey-server` (AzooKeyKanaKanjiConverter + Zenzai model)
- Rust toolchain (built automatically by `keybayctl import`)

## Import into Keybay

```bash
keybayctl import https://github.com/neutron42-jp/keybay-hazkey.git
# or from a local clone:
keybayctl import /path/to/keybay-hazkey
```

You can also add/update/remove it directly from the **Modules** button in `keybay-settings`.

## Provided Slots

| Slot | Plugin ID | Description |
|---|---|---|
| **Keymap** | `hazkey.keymap` | Customizable keybindings decoupled from backend (`plugins/keymap.ts`) |
| **Preedit** | `hazkey.preedit` | `hazkey-server` composing & live-conversion buffer |
| **Segmenter** | `hazkey.segmenter` | `hazkey-server` prefix / sub-hiragana clause splitting |
| **Converter** | `hazkey.converter` | Full `hazkey-server` + Zenzai neural ranking & suggestion integration |
| **Layout** | `hazkey.layout` | Live conversion preedit, cursor hiragana AUX, `[Press Tab to Select]`, `[1/N]` counter (`plugins/layout.ts`) |

## Settings Split

- **Converter Slot Tab (`hazkey.converter`)**: Zenzai toggle & inference step limit, surrounding context, live conversion mode, suggestion mode/count, and candidates per page.
- **Module Settings (`Modules` -> `Settings`)**: Learning history toggle, custom Zenzai `.gguf` weight override/path, and Zenzai profile hints (persona, topic, writing style, preference).
