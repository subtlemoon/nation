# Nation

A tiny, local-first, Notion-style notes app. No Electron: a ~580 KB native executable that renders its UI
with the WebView already built into the operating system (WebView2 on Windows, WebKit on macOS/Linux).

| | Nation | Typical Electron app |
|---|---|---|
| Download / install size | **~0.6 MB** (single `.exe`) | 150–300 MB |
| Memory at idle | ~25 MB (plus shared WebView2) | 200 MB+ |

## Download

Grab `nation-windows-x64.exe` from the [latest release](https://github.com/subtlemoon/nation/releases/latest) and run it.
No installer needed (Windows 10/11; WebView2 is built in).

## Features

- Nested pages in a sidebar tree, with icons, breadcrumbs, duplicate, move, and a Trash with restore
- Block editor: text, headings 1–3, to-do, bulleted and numbered lists, quote, callout, code, divider, sub-page
- `/` command menu and Markdown shortcuts (`#`, `##`, `###`, `-`, `1.`, `[]`, `>`, ```` ``` ````, `---`)
- Inline bold / italic / underline / strike / code / links from a selection toolbar
- Drag blocks by the `⋮⋮` handle; Tab / Shift+Tab to indent
- Paste Markdown and it becomes blocks; copy any page out as Markdown
- Quick search across titles and content (Ctrl+K)
- Light, dark, or follow-system theme
- Autosaves to one JSON file, written atomically

## Shortcuts

| Keys | Action |
|---|---|
| Ctrl+K / Ctrl+P | Search pages |
| Ctrl+N | New page |
| Ctrl+\\ | Toggle sidebar |
| Ctrl+Enter | Toggle to-do / new block below |
| Ctrl+Shift+↑ / ↓ | Move block |
| Ctrl+D | Duplicate block |
| Ctrl+E | Inline code |
| Ctrl+K (with text selected) | Add link |
| Ctrl+click a link | Open it in your browser |

## Where your data lives

`%APPDATA%\nation\workspace.json` on Windows (`$XDG_DATA_HOME/nation` or `~/.local/share/nation` elsewhere).
It's plain JSON, so you can back it up or sync it however you like.

## Build

Needs the Rust toolchain. On Windows 10/11 the WebView2 runtime is already installed.

```sh
cargo build --release
# -> target/release/nation.exe
```

The release profile is tuned for size (`opt-level = "z"`, LTO, `panic = "abort"`, stripped symbols).

To publish a new version, bump `version` in `Cargo.toml`, then push a tag — GitHub Actions builds the `.exe`
and attaches it to a release:

```sh
git tag v0.2.0 && git push origin v0.2.0
```

## How it's made

- `src/main.rs` — ~120 lines of Rust using [`tao`](https://crates.io/crates/tao) (window) and
  [`wry`](https://crates.io/crates/wry) (system WebView). It loads the UI, injects the saved workspace at startup,
  and writes it back when the page sends a `save:` message.
- `ui/index.html` — the whole editor in one dependency-free HTML/CSS/JS file, embedded into the binary at compile time.
