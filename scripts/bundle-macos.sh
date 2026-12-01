#!/bin/sh
# Builds a universal (Apple silicon + Intel) DockBat.app in target/DockBat.app.
# LSUIElement keeps the app out of the Dock: it only lives in the menu bar.
set -eu
cd "$(dirname "$0")/.."

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
rustup target add aarch64-apple-darwin x86_64-apple-darwin >/dev/null
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin

APP=target/DockBat.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"
lipo -create -output "$APP/Contents/MacOS/dockbat" \
    target/aarch64-apple-darwin/release/dockbat \
    target/x86_64-apple-darwin/release/dockbat

cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>DockBat</string>
    <key>CFBundleDisplayName</key><string>DockBat</string>
    <key>CFBundleIdentifier</key><string>io.github.dockbat</string>
    <key>CFBundleExecutable</key><string>dockbat</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>${VERSION}</string>
    <key>CFBundleVersion</key><string>${VERSION}</string>
    <key>LSMinimumSystemVersion</key><string>11.0</string>
    <key>LSUIElement</key><true/>
</dict>
</plist>
EOF

# Ad-hoc signature so Apple silicon will run it; not notarized.
codesign --force --sign - "$APP"
echo "Built $APP"
