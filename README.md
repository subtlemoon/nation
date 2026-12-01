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

Get **`nation_<version>_x64-setup.exe`** from the [latest release](https://github.com/subtlemoon/nation/releases/latest)
and run it. It installs for your user only (no admin prompt) into `%LOCALAPPDATA%\Nation`, adds Nation to the
Start menu (and the desktop, if you tick the box), and shows up in **Settings → Apps**, where you can
uninstall it. Uninstalling never deletes your notes.

Prefer not to install? `nation-windows-x64.exe` on the same page runs as-is.

### Updates

Installed copies keep themselves up to date from GitHub Releases. Shortly after launch, and every
6 hours while open, Nation checks for a newer release, downloads its installer in the background and
verifies it against the size and SHA-256 checksum GitHub publishes. When it's ready, a
**Restart to update** button appears at the bottom of the sidebar. It saves your work, installs the
update (no new shortcuts; settings and notes untouched) and reopens Nation. The current version and a
*Check for updates* button are always at the bottom of the sidebar.

The portable exe can't replace itself, so it just tells you when a new version is out.

## Features

- Nested pages in a sidebar tree, with icons, covers, breadcrumbs, duplicate, move, and a Trash with restore
- Block editor: text, headings 1–3, to-do, bulleted and numbered lists, toggles, quote, callout, code,
  divider, simple tables, images, sub-pages, and links to other pages
- **Databases**, inline or as their own page:
  - properties: text, number, select, multi-select, status, date (and ranges), checkbox, URL, email,
    phone, person, relations to other rows, created/edited time
  - views: table, board (grouped by status or select), list and calendar, each with its own sort,
    filters and visible properties
  - every row is a page, with its properties shown at the top
- **Import from Notion**: choose the .zip from Notion's export and everything comes across (see below)
- `/` command menu and Markdown shortcuts at the start of a line (`#`, `##`, `###`, `-`, `1.`, `[]`, `>`, ```` ``` ````, `---`)
- Inline **bold**, *italic*, ~~strike~~, `code` and [links](https://example.com), written as Markdown; the
  symbols hide when you're not editing that line. Select text for a formatting toolbar.
- Drag blocks by the `⠿` handle; Tab / Shift+Tab to indent; drop image files onto the window
- Paste Markdown and it becomes blocks; copy any page out as Markdown
- Quick search across titles and content (Ctrl+K)
- Light, dark, or follow-system theme
- Autosaves to one JSON file, written atomically; only one copy of the app can run at a time

## Moving from Notion

1. In Notion: **Settings → General → Export all workspace content**, format **Markdown & CSV**,
   include everything and subpages. Notion emails you a .zip.
2. In Nation: **Import from Notion…** at the bottom of the sidebar, and pick that .zip.

Pages, sub-pages, databases (with their rows, properties and values), images, attachments, callouts,
tables, to-dos and links between pages are imported. Column types are worked out from the values, and
each database gets table, board and calendar views where they make sense.

Notion's export leaves some things out, so they can't come across: page icons, relation and formula
columns, saved database views, side-by-side columns (content is kept, one after another) and buttons.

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

To build the installer, install [cargo-packager](https://github.com/crabnebula-dev/cargo-packager)
(`cargo install cargo-packager --version 0.11.8 --locked`) and run:

```sh
cargo packager --release
# -> target/packages/nation_<version>_x64-setup.exe
```

### Releasing

Bump `version` in `Cargo.toml`, commit, then push a matching tag. GitHub Actions builds the installer and
the portable exe and publishes the release; installed copies pick it up automatically.

```sh
git tag v0.4.0 && git push origin v0.4.0
```

The workflow refuses to publish if the tag and the `Cargo.toml` version differ, because installed copies
compare the two to decide whether to update.

## How it's made

- `src/model.rs` — pages and blocks, loading/saving, Markdown parsing, and the v0.1 HTML import.
- `src/app.rs` — app state and page/block operations.
- `src/app/keys.rs` — editor keys (Enter splits a block, Backspace merges, arrows move between blocks…).
- `src/app/view.rs` — drawing: sidebar, page, blocks, menus, search and trash.
- `src/db.rs`, `src/app/dbview.rs` — databases: properties, values, views, and their UI.
- `src/import.rs` — the Notion export importer.
- `src/images.rs`, `src/app/blocks.rs` — images (decoded in the background, unloaded when off screen), tables, covers.
- `src/update.rs` — the GitHub Releases updater.
- `installer/installer.nsi` — cargo-packager's NSIS template, changed to put the shortcut directly in the
  Start menu instead of a sub-folder.
- `icons/` — the app icon; `build.rs` embeds it and the version info into the exe.

Why it's light:

- **One process** rendering with OpenGL, instead of a browser engine's browser, GPU, renderer and
  utility processes.
- **System fonts are memory-mapped**, not loaded: Segoe UI, Consolas and Segoe UI Emoji are shared with
  the rest of Windows and only the glyphs actually drawn are paged in.
- **Small glyph texture.** egui normally sizes its glyph atlas to the GPU's maximum texture width
  (16384 px, 64 KB per row); Nation caps it at 2048 px, which saved ~35 MB.
- OpenGL beat wgpu here (~57 MB vs ~470 MB). Build with `--no-default-features --features wgpu` to compare.
