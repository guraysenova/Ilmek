#!/bin/sh
set -eu
version=${ILMEK_VERSION:-$(awk -F '"' '/^version = / {print $2; exit}' Cargo.toml)}
mkdir -p dist
stage=$(mktemp -d)
chmod 755 "$stage"
install -Dm755 target/release/ilmek "$stage/usr/bin/ilmek"
mkdir -p "$stage/usr/share/applications"
cat > "$stage/usr/share/applications/ilmek.desktop" <<'END'
[Desktop Entry]
Name=Ilmek
Type=Application
Exec=ilmek
Icon=ilmek
StartupWMClass=ilmek
Categories=Development;RevisionControl;
Comment=Manage multiple Git repositories and review changes
Keywords=Git;GitHub;GitLab;repositories;version control;
END
mkdir -p "$stage/usr/share/icons/hicolor/scalable/apps"
cp assets/ilmek.svg "$stage/usr/share/icons/hicolor/scalable/apps/ilmek.svg"
python3 scripts/icon.py --linux "$stage/usr/share/icons/hicolor"
install -d "$stage/usr/share/doc/ilmek"
cp LICENSE VIEWER-NOTICES.md vendor/eframe/LICENSE-APACHE vendor/eframe/LOCAL-CHANGES.md "$stage/usr/share/doc/ilmek/"
tar -czf dist/Ilmek-Linux-x64.tar.gz -C "$stage/usr/bin" ilmek \
    -C "$stage/usr/share/doc/ilmek" LICENSE LICENSE-APACHE VIEWER-NOTICES.md LOCAL-CHANGES.md \
    -C "$stage/usr/share/applications" ilmek.desktop \
    -C "$stage/usr/share/icons/hicolor/scalable/apps" ilmek.svg \
    -C "$stage/usr/share/icons/hicolor/512x512/apps" ilmek.png
mkdir "$stage/DEBIAN"
cat > "$stage/DEBIAN/control" <<END
Package: ilmek
Version: $version
Architecture: amd64
Maintainer: Ilmek
Depends: git, libgl1, libxkbcommon0
Description: Desktop multi-repository Git client
END
dpkg-deb --root-owner-group --build "$stage" dist/Ilmek-Linux-x64.deb
mkdir -p "$HOME/rpmbuild/SPECS" "$HOME/rpmbuild/RPMS" "$HOME/rpmbuild/BUILD" "$HOME/rpmbuild/SOURCES" "$HOME/rpmbuild/SRPMS"
cat > "$HOME/rpmbuild/SPECS/ilmek.spec" <<END
Name: ilmek
Version: $version
Release: 1
Summary: Desktop multi-repository Git client
License: MIT AND Apache-2.0 AND BSD-3-Clause
Requires: git
%description
Ilmek
%install
mkdir -p %{buildroot}
cp -R "$stage/usr" %{buildroot}/
%files
/usr/share/doc/ilmek
/usr/bin/ilmek
/usr/share/applications/ilmek.desktop
/usr/share/icons/hicolor/scalable/apps/ilmek.svg
/usr/share/icons/hicolor/*/apps/ilmek.png
END
rpmbuild -bb "$HOME/rpmbuild/SPECS/ilmek.spec"
cp "$HOME"/rpmbuild/RPMS/x86_64/ilmek-"$version"-*.rpm dist/Ilmek-Linux-x64.rpm
cp "$stage/usr/share/applications/ilmek.desktop" "$stage/"
cp assets/ilmek-512.png "$stage/ilmek.png"
ln -s ilmek.png "$stage/.DirIcon"
ln -s usr/bin/ilmek "$stage/AppRun"
curl -fsSL https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage -o "$RUNNER_TEMP/appimagetool"
chmod +x "$RUNNER_TEMP/appimagetool"
ARCH=x86_64 "$RUNNER_TEMP/appimagetool" --appimage-extract-and-run "$stage" dist/Ilmek-Linux-x64.AppImage
