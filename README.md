# NewChar

macOS-style press-and-hold character picker for Wayland compositors (`niri`, Sway, Hyprland, etc.), built in Rust as a native Wayland Input Method (`zwp_input_method_v2` + `zwp_input_popup_surface_v2` + `zwp_virtual_keyboard_v1`).

> The original 2022 Python prototype is preserved under the `v1-python` git tag.

## Compositor support

`newchar` requires a Wayland compositor exposing both `zwp_input_method_v2` and `zwp_virtual_keyboard_v1`:

| Compositor | Supported | Notes |
| :--- | :---: | :--- |
| **niri**, **Hyprland**, **Sway**, **River**, **Labwc**, **Wayfire** (Smithay / wlroots) | Yes | Native caret-anchored popup via `zwp_input_popup_surface_v2` |
| **GNOME (Mutter)** | No | Mutter does not expose `zwp_input_method_v2` / `zwp_virtual_keyboard_v1` (uses IBus/D-Bus internally) |
| **KDE Plasma (KWin)** | No | KWin restricts input methods to `zwp_input_method_v1` configured in System Settings |

## How it works

1. `newchar` registers as a Wayland Input Method (`zwp_input_method_v2`) and only grabs keyboard input while a `zwp_text_input_v3` text field is focused.
2. Normal taps commit immediately with zero preedit underline.
3. Holding a configured key for `hold_ms` opens a `zwp_input_popup_surface_v2` picker positioned by the compositor right below your text cursor.
4. Pick a variant with top-row `1`–`9`, numpad `KP1`–`KP9` (useful on split keyboards with number layers), `←`/`→`, repeating the trigger key, or `Space`/`Enter`. `Esc` cancels and keeps the original character.
5. Runs entirely as a regular user process — no `sudo`, no `/dev/input`, and no mouse-grabbing issues.

## Configuration

`newchar` reads `~/.config/newchar/config.toml` (or the path passed via `--config <path>`). Every field is optional; omitted keys fall back to their defaults.

To generate a starter config file:

```sh
mkdir -p ~/.config/newchar
newchar --print-default-config > ~/.config/newchar/config.toml
```

### `[general]`

| Option | Default | Description |
| :--- | :--- | :--- |
| `hold_ms` | `280` | Hold duration (ms) before opening the picker. |
| `replace_delay_ms` | `12` | Delay (ms) between the synthetic `Backspace` and committing the selected string. Increase slightly (e.g. `20`) if a slow client leaves the base character behind. |
| `auto_commit_single` | `false` | When `true`, keys with only one variant (e.g. `? = ["¿"]`) replace the base character immediately on hold without showing a popup. |
| `inherit_default_chars` | `true` | When `true`, `[chars]`, `[chars_add]`, and `[chars_remove]` apply on top of the built-in macOS-style defaults. Set to `false` to start from an empty table. |

### `[theme]`

Colors accept `#RGB`, `#RRGGBB`, or `#RRGGBBAA` (hex with alpha).

| Option | Default | Description |
| :--- | :--- | :--- |
| `layout` | `"horizontal"` | Set to `"numpad"` for a 3×3 grid matching a physical keypad (top row 7–9, middle 4–6, bottom 1–3). Use `↑` and `↓` to cycle within a column. Unused positions stay blank. Lists longer than nine use the horizontal layout. |
| `background` | `"#0b0e14f5"` | Popup background color. |
| `background_opacity` | Alpha from `background` | Override the popup background alpha from `0.0` (transparent) to `1.0` (opaque). The border, text, numbers and selection keep their own opacity. |
| `border` | `"#1f2430e6"` | Popup border color. |
| `text` | `"#e6e1cf"` | Unselected item text color. |
| `number` | `"#5c6773"` | Unselected index label (`1`–`9`) color. |
| `selected_background` | `"#ffb454"` | Highlighted cell background color. |
| `selected_text` | `"#0b0e14"` | Highlighted item text color. |
| `selected_number` | `"#0b0e14cc"` | Highlighted index label color. |
| `font` | `"Sans"` | Pango font family name. |
| `font_size` | `17.0` | Item text font size. |
| `number_font_size` | `9.0` | Index label font size. |
| `border_radius` | `10.0` | Corner radius for the popup and highlighted cell. |
| `scale` | `0` | Buffer scale (`0` = automatic HiDPI via `wl_surface.preferred_buffer_scale`; or `1`, `2`, `3` to force). |

### `[chars]`, `[chars_add]`, `[chars_remove]`

Maps any trigger character (letters, punctuation, symbols) to a list of UTF-8 strings (accents, symbols, emojis, words, or kaomoji). Each cell automatically resizes to fit longer strings while keeping single characters uniform.

- **`[chars]`** overrides a specific key (set `key = []` to disable a default key completely). All other built-in keys are preserved unless `general.inherit_default_chars = false`.
- **`[chars_add]`** appends extra variants to a key without removing its existing defaults.
- **`[chars_remove]`** removes specific variants from a key while keeping the rest.
- Uppercase entries (`A`, `E`, `N`, etc.) are automatically generated from lowercase single-character keys unless explicitly overridden.

Example:

```toml
[chars]
d = []                       # disable 'd' completely
z = ["ž"]                    # replace 'z' variants

[chars_add]
s = ["¯\\_(ツ)_/¯"]          # keep 's' defaults and append a kaomoji

[chars_remove]
a = ["å", "æ", "ā"]          # remove only these three from 'a'
```

Built-in defaults:

```toml
[chars]
a = ["á", "à", "ä", "â", "ã", "å", "æ", "ā"]
c = ["ç", "ć", "č"]
d = ["ð", "ď"]
e = ["é", "è", "ë", "ê", "ē", "ė", "ę"]
g = ["ğ", "ġ"]
i = ["í", "ì", "ï", "î", "ī", "į"]
l = ["ł", "ľ", "ĺ"]
n = ["ñ", "ń", "ň", "ņ"]
o = ["ó", "ò", "ö", "ô", "õ", "ø", "œ", "ō"]
r = ["ř", "ŕ"]
s = ["ß", "ś", "š", "ş"]
t = ["þ", "ť", "ț"]
u = ["ú", "ù", "ü", "û", "ū", "ů"]
y = ["ý", "ÿ"]
z = ["ž", "ź", "ż"]
"?" = ["¿"]
"!" = ["¡"]
"-" = ["—", "–", "•"]
"$" = ["€", "£", "¥", "¢"]
```

## NixOS / Home Manager

Add `newchar` as a flake input:

```nix
inputs.newchar.url = "github:kakxem/NewChar";
```

Import `inputs.newchar.homeManagerModules.default` and enable the user service (runs automatically on login via `graphical-session.target`, no `sudo` required):

```nix
services.newchar = {
  enable = true;
  settings = {
    general = {
      hold_ms = 280;
      auto_commit_single = false;
    };
    theme = {
      background = "#0b0e14f5";
      background_opacity = 0.8;
      border = "#1f2430e6";
      text = "#e6e1cf";
      number = "#5c6773";
      selected_background = "#ffb454";
      selected_text = "#0b0e14";
      selected_number = "#0b0e14cc";
    };
  };
};
```

## Building from source

Requires Rust, `pkg-config`, `cairo`, `pango`, `wayland`, and `libxkbcommon`.

```sh
nix develop
cargo test
cargo build --release
```

## License

MIT
