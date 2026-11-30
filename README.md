# Nation

A local-first, Notion-style notes app built to use as little memory as possible. No Electron and no
web engine: it's a native Rust app that draws its own interface with [egui](https://github.com/emilk/egui)
on the GPU, in a single process.

Measured on Windows 11 (private memory, all processes, idle with the welcome page open):

| | RAM | Processes |
|---|---|---|
| **Nation** | **~57 MB** | 1 |
| Nation v0.1 (WebView2) | ~260 MB | 8 |
| Typical Electron app | 300 MB+ | 4+ |

Idle CPU is ~0%: the window only redraws when you type, click or move the mouse.

## Download

Grab `nation-windows-x64.exe` from the [latest release](https://github.com/subtlemoon/nation/releases/latest) and run it.
No installer needed.

## Features

- Nested pages in a sidebar tree, with icons, breadcrumbs, duplicate, move, and a Trash with restore
- Block editor: text, headings 1–3, to-do, bulleted and numbered lists, quote, callout, code, divider, sub-page
- `/` command menu and Markdown shortcuts at the start of a line (`#`, `##`, `###`, `-`, `1.`, `[]`, `>`, ```` ``` ````, `---`)
- Inline **bold**, *italic*, ~~strike~~, `code` and [links](https://example.com), written as Markdown; the
  symbols hide when you're not editing that line. Select text for a formatting toolbar.
- Drag blocks by the `⠿` handle; Tab / Shift+Tab to indent
- Paste Markdown and it becomes blocks; copy any page out as Markdown
- Quick search across titles and content (Ctrl+K)
- Light, dark, or follow-system theme
- Autosaves to one JSON file, written atomically; only one copy of the app can run at a time

## Shortcuts

| Keys | Action |
|---|---|
| Ctrl+K / Ctrl+P | Search pages |
| Ctrl+N | New page |
| Ctrl+\\ | Toggle sidebar |
| Ctrl+B / Ctrl+I / Ctrl+E / Ctrl+Shift+X | Bold / italic / inline code / strikethrough |
| Ctrl+K (with text selected) | Add link |
| Ctrl+click a link | Open it in your browser |
| Ctrl+Enter | Toggle to-do / new block below |
| Ctrl+Shift+↑ / ↓ | Move block |
| Ctrl+D | Duplicate block |
| Shift+Enter | Line break inside a block |
| Ctrl+S | Save now (it also saves automatically) |

## Where your data lives

`%APPDATA%\nation\workspace.json` on Windows (`$XDG_DATA_HOME/nation` or `~/.local/share/nation` elsewhere).
It's plain JSON, so you can back it up or sync it however you like. Files from v0.1 are converted
automatically the first time you open them.

## Build

Needs the Rust toolchain.

```sh
cargo build --release
# -> target/release/nation.exe
```

To publish a new version, bump `version` in `Cargo.toml`, then push a tag — GitHub Actions builds the `.exe`
and attaches it to a release:

```sh
git tag v0.2.0 && git push origin v0.2.0
```

## How it's made

- `src/model.rs` — pages and blocks, loading/saving, Markdown parsing, and the v0.1 HTML import.
- `src/app.rs` — app state and page/block operations.
- `src/app/keys.rs` — editor keys (Enter splits a block, Backspace merges, arrows move between blocks…).
- `src/app/view.rs` — drawing: sidebar, page, blocks, menus, search and trash.

Why it's light:

- **One process** rendering with OpenGL, instead of a browser engine's browser, GPU, renderer and
  utility processes.
- **System fonts are memory-mapped**, not loaded: Segoe UI, Consolas and Segoe UI Emoji are shared with
  the rest of Windows and only the glyphs actually drawn are paged in.
- **Small glyph texture.** egui normally sizes its glyph atlas to the GPU's maximum texture width
  (16384 px, 64 KB per row); Nation caps it at 2048 px, which saved ~35 MB.
- OpenGL beat wgpu here (~57 MB vs ~470 MB). Build with `--no-default-features --features wgpu` to compare.
