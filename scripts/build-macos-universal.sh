#!/usr/bin/env bash
set -euo pipefail

# Builds a macOS Universal (Apple Silicon arm64 + Intel x86_64) binary and SwiftView.app bundle.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$ROOT_DIR"

echo "==> Ensuring macOS Rust targets are installed..."
rustup target add aarch64-apple-darwin x86_64-apple-darwin

echo "==> Building arm64 release..."
cargo build --release --target aarch64-apple-darwin

echo "==> Building x86_64 release..."
cargo build --release --target x86_64-apple-darwin

mkdir -p dist/SwiftView.app/Contents/MacOS
mkdir -p dist/SwiftView.app/Contents/Resources

echo "==> Combining into macOS Universal binary via lipo..."
lipo -create \
  target/aarch64-apple-darwin/release/SwiftView \
  target/x86_64-apple-darwin/release/SwiftView \
  -output dist/SwiftView

cp dist/SwiftView dist/SwiftView.app/Contents/MacOS/SwiftView
chmod +x dist/SwiftView dist/SwiftView.app/Contents/MacOS/SwiftView

if [ -f assets/SwiftView.icns ]; then
  cp assets/SwiftView.icns dist/SwiftView.app/Contents/Resources/AppIcon.icns
fi

cat > dist/SwiftView.app/Contents/Resources/Credits.rtf <<'EOF'
{\rtf1\ansi\ansicpg1252\cocoartf2761
{\fonttbl\f0\fswiss\fcharset0 Helvetica;}
\pard\tx560\tx1120\tx1680\qc\partightenfactor0
\f0\fs22 SwiftView is a native cross-platform spatial tree notepad and code editor built in pure Rust.\line\line
Explore folders as color-coded nested bubbles on an infinite dotted canvas, and edit any file individually in scrollable syntax-highlighted editors.
}
EOF

cat > dist/SwiftView.app/Contents/Info.plist <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>SwiftView</string>
    <key>CFBundleDisplayName</key>
    <string>SwiftView</string>
    <key>CFBundleIdentifier</key>
    <string>dev.swiftview.app</string>
    <key>CFBundleVersion</key>
    <string>0.1.0</string>
    <key>CFBundleShortVersionString</key>
    <string>0.1.0</string>
    <key>CFBundleGetInfoString</key>
    <string>SwiftView 0.1.0 — Spatial tree notepad and code editor built in Rust.</string>
    <key>NSHumanReadableCopyright</key>
    <string>© 2026 SwiftView</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundleExecutable</key>
    <string>SwiftView</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>LSMinimumSystemVersion</key>
    <string>11.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
EOF

echo "==> Verifying architectures..."
file dist/SwiftView
lipo -info dist/SwiftView

echo "==> Creating release archives..."
tar -C dist -czf dist/SwiftView-macos-universal.tar.gz SwiftView
(cd dist && zip -qry SwiftView-macos-universal.zip SwiftView.app)

echo "Done! Artifacts in dist/:"
ls -lh dist/SwiftView dist/SwiftView-macos-universal.tar.gz dist/SwiftView-macos-universal.zip
