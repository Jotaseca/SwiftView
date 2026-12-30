# SwiftView

**SwiftView** is a native, cross-platform spatial tree notepad and code editor built in pure Rust (`eframe`/`egui`, `syntect`, `rfd`).

Browse folders as an interactive node tree on an infinite dotted canvas, expand any directory with a click, and open individual files in resizable, scrollable, syntax-highlighted editor rectangles — saving each file independently.

## Preview

### Radial View


<img width="1104" height="946" alt="Screenshot 2026-12-30 at 13 21 26" src="https://github.com/Jotaseca/SwiftView/blob/main/demo/radial.png" />

### Tree View


<img width="1048" height="1163" alt="Screenshot 2026-12-30 at 13 21 58" src="https://github.com/Jotaseca/SwiftView/blob/main/demo/tree.png" />


## Features

- **Spatial Directory Tree & Color-Coded Bubbles**: Click any folder node to expand or collapse its contents into color-coded nested bubbles on an infinite dotted canvas with spring animations and zero-crossing radial arrows.
- **Individual File Editors**: Click any file node to toggle its scrollable, resizable editor rectangle (with syntax highlighting, synchronized line numbers, per-file Undo/Redo, auto-indent, `Tab`/`Shift+Tab` block indentation, live `Ln, Col` + matching bracket hint, in-file Find, reload/revert, Maximize distraction-free mode, and an individual **Save** button).
- **Live Filesystem Sync & Saved Layouts**: Automatically detects external file changes on disk while preserving unsaved buffers, remembers recent folders, and restores each workspace's expanded directories, open editors, custom card sizes, pinned positions, and camera view.
- **Quick-Jump, Extension Filter & Open Editors Bar**: Press `Cmd/Ctrl+K` (or `Cmd/Ctrl+P`) to fuzzy-find any file or folder in the project (even inside collapsed folders), filter the canvas by file extension, or jump between open editors from the floating top bar.
- **Drag-to-Move & OS Drop**: Drag a file pill onto any folder pill or bubble on the canvas to move it on disk, or drag folders/files directly from Finder/Explorer onto the SwiftView window.
- **Dual Layouts & Native Menus**: Switch between **Radial** bubbles and **Left-to-Right Tree** views, drag nodes freely (`Shift+Drag` moves an entire branch), re-pack with **Pack**, and access all actions from both the top toolbar and native macOS menu bar.
- **Multiplatform & Universal**: Pure Rust dependencies (no WebView, no C regex library) targeting:
  - **macOS**: Apple Silicon (`aarch64-apple-darwin`) + Intel (`x86_64-apple-darwin`) universal binary & `.app` bundle
  - **Windows**: `x86_64-pc-windows-msvc` & `aarch64-pc-windows-msvc`
  - **Linux**: `x86_64-unknown-linux-gnu` & `aarch64-unknown-linux-gnu`
- **Edit multiple files at once**:
<img width="1682" height="1135" alt="Screenshot 2026-12-30 at 13 22 31" src="https://github.com/Jotaseca/SwiftView/blob/main/demo/tree_multiple.png" />

## Running Locally

```bash
# Launch SwiftView and choose a folder via the Open Folder button (Cmd/Ctrl+O)
cargo run --release

# Or open a directory directly from the command line
cargo run --release -- /path/to/your/folder
```

## Building Multiplatform & Universal Binaries

### macOS Universal (`arm64` + `x86_64`)

```bash
chmod +x scripts/build-macos-universal.sh
./scripts/build-macos-universal.sh
```

Produces `dist/SwiftView` (universal binary), `dist/SwiftView.app`, and release archives in `dist/`.

### Windows (`x86_64` & `arm64`)

```powershell
rustup target add x86_64-pc-windows-msvc aarch64-pc-windows-msvc
cargo build --release --target x86_64-pc-windows-msvc
cargo build --release --target aarch64-pc-windows-msvc
```

### Linux (`x86_64` & `arm64`)

```bash
# Debian / Ubuntu build dependencies
sudo apt-get install -y libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libgl1-mesa-dev

cargo build --release --target x86_64-unknown-linux-gnu
# or on ARM64 Linux:
cargo build --release --target aarch64-unknown-linux-gnu
```

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `Cmd/Ctrl + O` | Open folder |
| `Cmd/Ctrl + K` / `Cmd/Ctrl + P` | Quick-Jump fuzzy file & folder palette |
| `Cmd/Ctrl + S` | Save focused file individually |
| `Cmd/Ctrl + Shift + S` | Save all modified files |
| `Cmd/Ctrl + Z` / `Cmd/Ctrl + Shift + Z` | Undo / Redo inside focused file editor |
| `Tab` / `Shift + Tab` | Indent / unindent line or selection by 4 spaces |
| `Cmd/Ctrl + F` | Search nodes & files (or in-file Find when typing inside an editor) |
| `Cmd/Ctrl + L` | Re-pack visible tree layout |
| `Cmd/Ctrl + 0` | Fit entire tree in view |
| `Cmd/Ctrl + =` / `-` | Zoom in / out |
| `Cmd/Ctrl + R` / `F5` | Refresh tree from disk |
| `Esc` | Close Quick-Jump / exit Maximized editor / clear search or filter |
| `V` / `H` | Switch between Select and Pan tools |
| `Space + Drag` or `Middle Drag` | Pan canvas from anywhere |
| `Shift + Drag` on folder | Move folder together with its visible branch |
