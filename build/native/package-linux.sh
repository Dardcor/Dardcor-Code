#!/usr/bin/env bash
set -euo pipefail
version=$1
arch=$2
deb_arch=$(dpkg --print-architecture)
rpm_arch=$(rpm --eval '%{_arch}')
work=$(mktemp -d)
root="$work/root"
prefix="release_assets/Dardcor-Code_$version"
mkdir -p release_assets "$root/usr/bin" "$root/usr/share/applications" "$root/usr/share/icons/hicolor/192x192/apps" "$root/usr/share/doc/dardcor-code"
install -m755 target/release/dardcor-code "$root/usr/bin/"
install -m644 LICENSE.txt ThirdPartyNotices.txt "$root/usr/share/doc/dardcor-code/"
install -m644 crates/dardcor-editor/assets/code-192.png "$root/usr/share/icons/hicolor/192x192/apps/dardcor-code.png"
cat > "$root/usr/share/applications/dardcor-code.desktop" <<'EOF'
[Desktop Entry]
Name=Dardcor Code
Type=Application
Exec=dardcor-code %f
Icon=dardcor-code
Terminal=false
Categories=Development;TextEditor;
MimeType=text/plain;
EOF
tar -czf "${prefix}_$arch.tar.gz" -C "$root" usr
mkdir "$root/DEBIAN"
cat > "$root/DEBIAN/control" <<EOF
Package: dardcor-code
Version: $version
Section: editors
Priority: optional
Architecture: $deb_arch
Maintainer: Dardcor Corporation
Depends: libc6, libgcc-s1, libgl1, libxkbcommon0, libwayland-client0, libx11-6
Description: Dardcor Code pure native Rust IDE and AI router
EOF
dpkg-deb --build --root-owner-group "$root" "${prefix}_$deb_arch.deb"
cat > "$work/editor.spec" <<EOF
Name: dardcor-code
Version: ${version//-/_}
Release: 1
Summary: Dardcor Code pure native Rust IDE
License: MIT
%description
Unified pure native Rust code editor and AI router.
%install
mkdir -p %{buildroot}
cp -a "$root/usr" %{buildroot}/
%files
/usr/bin/dardcor-code
/usr/share/applications/dardcor-code.desktop
/usr/share/icons/hicolor/192x192/apps/dardcor-code.png
/usr/share/doc/dardcor-code
EOF
rpmbuild --define "_topdir $work/rpmbuild" -bb "$work/editor.spec"
cp "$work"/rpmbuild/RPMS/"$rpm_arch"/*.rpm "${prefix}_$rpm_arch.rpm"
