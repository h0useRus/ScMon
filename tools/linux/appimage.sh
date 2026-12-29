#!/bin/sh
# Builds the Linux release file ScMon-<version>-x86_64.AppImage from the built apps. Used by
# .github/workflows/release.yml; locally in Podman (after a release build there):
#   tools\linux\check.ps1 sh tools/linux/appimage.sh 0.0.0 /target/appimage /target/release
#
# The AppImage carries ScMon (it starts) and ScCoPilot next to it (the tray menu starts it from
# there), the licence and the desktop entry; GTK, the AppIndicator and the X11/Wayland libraries
# come from the system (every desktop has them), except BUNDLED: the window library loads them
# at run time, and systems with GTK may not have them.
# appimagetool and the AppImage runtime are pinned by SHA-256.
set -eu

VERSION=$1
OUT=$2
BIN=${3:-target/release}
SRC=$(cd "$(dirname "$0")/../.." && pwd)

TOOL_URL=https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
TOOL_SHA=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
RUNTIME_URL=https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
RUNTIME_SHA=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d

# Not libxkbcommon.so.0 itself: GTK needs it, so the system's (newer) copy is always there.
BUNDLED="libxkbcommon-x11.so.0 libxcb-xkb.so.1"

TOOLS="$OUT/tools"
mkdir -p "$TOOLS"
fetch() { # url sha file
    if [ ! -f "$3" ] || ! echo "$2  $3" | sha256sum -c --status; then
        curl -sSfL -o "$3" "$1"
    fi
    echo "$2  $3" | sha256sum -c --quiet || { echo "$3: SHA-256 mismatch" >&2; exit 1; }
}
fetch "$TOOL_URL" "$TOOL_SHA" "$TOOLS/appimagetool"
fetch "$RUNTIME_URL" "$RUNTIME_SHA" "$TOOLS/runtime"
chmod +x "$TOOLS/appimagetool"

APPDIR="$OUT/ScMon.AppDir"
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/lib" "$APPDIR/usr/share/applications" \
    "$APPDIR/usr/share/icons/hicolor/256x256/apps"
install -m 755 "$BIN/ScMon" "$APPDIR/usr/bin/ScMon"
install -m 755 "$BIN/ScCoPilot" "$APPDIR/usr/bin/ScCoPilot"
for lib in $BUNDLED; do
    path=$(/sbin/ldconfig -p | awk -v l="$lib" '$1 == l && /x86-64/ { print $NF; exit }')
    [ -n "$path" ] || { echo "$lib not found: install it on the build system" >&2; exit 1; }
    install -m 644 "$path" "$APPDIR/usr/lib/$lib"
done
cp "$SRC/LICENSE" "$SRC/NOTICE" "$APPDIR/usr/bin/"
# The app icon, drawn by ScMon itself (the emblem on the accent circle, as on Windows).
"$BIN/ScMon" --render-icons "$OUT/icons" > /dev/null
cp "$OUT/icons/ScMon-256.png" "$APPDIR/usr/share/icons/hicolor/256x256/apps/scmon.png"
cp "$OUT/icons/ScMon-256.png" "$APPDIR/scmon.png"
cat > "$APPDIR/scmon.desktop" <<EOD
[Desktop Entry]
Type=Application
Name=SC Monitor
Comment=Telemetry gateway and dashboard for Star Citizen
Exec=ScMon
Icon=scmon
Categories=Game;Utility;
Terminal=false
X-AppImage-Version=$VERSION
EOD
cp "$APPDIR/scmon.desktop" "$APPDIR/usr/share/applications/"
cat > "$APPDIR/AppRun" <<'EOD'
#!/bin/sh
HERE=$(dirname "$(readlink -f "$0")")
export LD_LIBRARY_PATH="$HERE/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
exec "$HERE/usr/bin/ScMon" "$@"
EOD
chmod +x "$APPDIR/AppRun"

FILE="$OUT/ScMon-$VERSION-x86_64.AppImage"
# No FUSE in containers and CI: appimagetool runs from its extracted copy.
APPIMAGE_EXTRACT_AND_RUN=1 ARCH=x86_64 "$TOOLS/appimagetool" --no-appstream \
    --runtime-file "$TOOLS/runtime" "$APPDIR" "$FILE"
echo "$FILE"
