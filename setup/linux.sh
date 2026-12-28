#!/bin/bash
# Prépare RLC pour Linux, moteur de VLC compris. À lancer dans Ubuntu 22.04, après `cargo build --release`.
#   linux.sh <dossier app> <dossier de sortie>      -> RLC-<version>-x86_64.tar.gz, l'AppImage si appimagetool est là, et rlc_<version>_amd64.deb
set -e
app=$(realpath "$1"); out=$(realpath "$2"); here=$(dirname "$(realpath "$0")")
v=$(sed -n 's/^version = "\(.*\)"/\1/p' "$app/Cargo.toml" | head -1)
sys=/usr/lib/x86_64-linux-gnu
d=$(mktemp -d)/RLC; mkdir -p "$d/usr/bin/vlc/plugins" "$d/usr/lib" "$d/usr/share/applications" "$d/usr/share/icons/hicolor/scalable/apps" "$d/usr/share/doc/rlc"
cp "$app/target/release/rlc" "$d/usr/bin/"; strip "$d/usr/bin/rlc"
cp -L $sys/libvlc.so.5 $sys/libvlccore.so.9 "$d/usr/bin/vlc/"
# mêmes choix que moteur.py : ni l'interface de VLC, ni ses extensions, ni ses effets
for k in access access_output audio_filter audio_mixer audio_output codec demux keystore meta_engine misc mux packetizer spu stream_filter stream_out text_renderer video_chroma video_filter video_output; do
  [ -d $sys/vlc/plugins/$k ] && cp -r $sys/vlc/plugins/$k "$d/usr/bin/vlc/plugins/"
done
cd "$d/usr/bin/vlc/plugins"
find video_output -name '*.so' ! -name '*vmem*' ! -name '*vdummy*' -delete
rm -f codec/libx26[45]*_plugin.so codec/libqsv* codec/libfluidsynth* codec/libsvcdsub* demux/libsid* demux/libgme* demux/libmod* demux/libdemux_chromecast* stream_out/*chromecast* misc/libdbus* misc/libmedialibrary* access/libvnc* access/libscreen* access/libxcb* access/libdvb* access/libdtv* access/libvdr* access/liblinsys*
# ce dont le moteur a besoin, sauf ce que chaque Linux fournit déjà (et qui doit correspondre à la machine)
base='^(ld-linux|libc|libm|libdl|libpthread|librt|libresolv|libutil|libstdc\+\+|libgcc_s|libGL|libGLX|libGLdispatch|libEGL|libOpenGL|libdrm|libgbm|libX11|libX11-xcb|libxcb|libXext|libXau|libXdmcp|libasound|libfontconfig|libfreetype|libz|libexpat|libwayland-[a-z]+|libdbus-1|libsystemd|libcom_err|libuuid|libnss[a-z_0-9]*)[.-]'
find "$d/usr/bin/vlc" -name '*.so*' -exec ldd {} + 2>/dev/null | awk '$3 ~ /^\//{print $3}' | sort -u | while read -r l; do n=$(basename "$l"); case $n in libvlc.so*|libvlccore.so*) continue;; esac; [[ $n =~ $base ]] || cp -L "$l" "$d/usr/lib/"; done
# ces bibliothèques ne servent qu'au moteur : le pilote graphique, lui, doit trouver celles de la machine
for f in "$d"/usr/lib/*; do patchelf --set-rpath '$ORIGIN' "$f"; done
for f in "$d"/usr/bin/vlc/*.so*; do patchelf --set-rpath '$ORIGIN:$ORIGIN/../../lib' "$f"; done
find "$d/usr/bin/vlc/plugins" -name '*.so' -exec patchelf --set-rpath '$ORIGIN/../..:$ORIGIN/../../../../lib' {} +
$sys/vlc/vlc-cache-gen "$d/usr/bin/vlc/plugins" >/dev/null 2>&1
[ -s "$d/usr/bin/vlc/plugins/plugins.dat" ]
cp "$here/../brand/rlc-icon.svg" "$d/rlc.svg"; cp "$d/rlc.svg" "$d/usr/share/icons/hicolor/scalable/apps/"
cp "$here/../LICENSE" "$d/usr/share/doc/rlc/"; cp "$here"/licenses/* "$d/usr/share/doc/rlc/" 2>/dev/null || true
# d'où vient chaque bibliothèque livrée, pour les licences
{ echo "Linux : le moteur VLC et les bibliothèques livrées viennent des paquets d'Ubuntu ci-dessous, sans modification de leur code."
  echo "Linux: the VLC engine and the bundled libraries come from these Ubuntu packages, with their code unchanged."
  echo "Licences / licenses : https://changelogs.ubuntu.com/changelogs/   Code source / source code : https://launchpad.net/ubuntu/jammy/+source/<source>"; echo
  { ls "$d/usr/lib"; echo libvlc.so.5; echo libvlccore.so.9; } | while read -r n; do dpkg -S "$sys/$n" 2>/dev/null || dpkg -S "$(readlink -f "$sys/$n")" 2>/dev/null || dpkg -S "*/$n" 2>/dev/null | head -1; done | cut -d: -f1 | sort -u | xargs dpkg-query -W -f '${binary:Package} ${Version} (source : ${source:Package})\n' vlc-plugin-base
} > "$d/usr/share/doc/rlc/LINUX.txt"
cat > "$d/rlc.desktop" <<F
[Desktop Entry]
Type=Application
Name=RLC
GenericName=Media player
GenericName[fr]=Lecteur multimédia
Comment=Play your videos and music
Comment[fr]=Lire tes vidéos et ta musique
Exec=rlc %f
Icon=rlc
StartupWMClass=rlc
Categories=AudioVideo;Player;Video;Audio;
MimeType=video/mp4;video/x-matroska;video/webm;video/quicktime;video/x-msvideo;video/mpeg;video/ogg;video/3gpp;video/x-flv;audio/mpeg;audio/flac;audio/ogg;audio/opus;audio/mp4;audio/aac;audio/x-wav;audio/wav;
Terminal=false
F
cp "$d/rlc.desktop" "$d/usr/share/applications/"
cat > "$d/AppRun" <<'F'
#!/bin/sh
here=$(dirname "$(readlink -f "$0")")
exec "$here/usr/bin/rlc" "$@"
F
chmod +x "$d/AppRun"
mkdir -p "$out"; cd "$d/.."
tar czf "$out/RLC-$v-x86_64.tar.gz" RLC
tool=$(command -v appimagetool || true)
[ -n "$tool" ] && ARCH=x86_64 "$tool" --appimage-extract-and-run ${RUNTIME:+--runtime-file "$RUNTIME"} "$d" "$out/RLC-$v-x86_64.AppImage"
# le paquet pour Ubuntu, Mint et Debian : un double-clic, « Installer », et RLC est dans le menu
p=$(mktemp -d)/rlc; mkdir -p "$p/DEBIAN" "$p/usr/lib/rlc" "$p/usr/bin" "$p/usr/share/doc"
cp -r "$d/usr/bin" "$d/usr/lib" "$p/usr/lib/rlc/"; cp -r "$d/usr/share/applications" "$d/usr/share/icons" "$p/usr/share/"; cp -r "$d/usr/share/doc/rlc" "$p/usr/share/doc/"
ln -s ../lib/rlc/bin/rlc "$p/usr/bin/rlc"
printf 'RLC\nhttps://github.com/dimitrimabom/RLC\nGPL-3.0-only : voir LICENSE et LINUX.txt dans ce dossier.\n' > "$p/usr/share/doc/rlc/copyright"
cat > "$p/DEBIAN/control" <<F
Package: rlc
Version: $v
Architecture: amd64
Maintainer: Dimitri Mabom <dimitrimabom@users.noreply.github.com>
Installed-Size: $(du -sk "$p/usr" | cut -f1)
Depends: libc6 (>= 2.35), libstdc++6, libgcc-s1, libfontconfig1, libfreetype6, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxrandr2, libxkbcommon0, libxkbcommon-x11-0, libegl1, libgl1, libasound2 | libasound2t64, libdrm2, zlib1g, libexpat1
Recommends: xdg-desktop-portal, xdg-utils
Section: video
Priority: optional
Homepage: https://dimitrimabom.github.io/RLC/
Description: Media player for videos and music
 RLC plays your videos and your music, with a library, playlists,
 subtitles and a small always-visible window. The VLC engine is included.
F
find "$p/usr" -type d -exec chmod 755 {} +; find "$p/usr" -type f -exec chmod 644 {} +; chmod 755 "$p/usr/lib/rlc/bin/rlc"
dpkg-deb --root-owner-group -Zxz --build "$p" "$out/rlc_${v}_amd64.deb"
du -sh "$d" "$d/usr/lib" "$d/usr/bin/vlc"; du -m "$d"/usr/lib/* | sort -rn | head -12; ls -la "$out"/RLC-$v-x86_64* "$out"/rlc_*
