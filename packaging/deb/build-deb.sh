#!/bin/sh
# Builds target/deb/paperweight_<version>_<arch>.deb.
#
#   packaging/deb/build-deb.sh x86_64-unknown-linux-musl     # amd64
#   packaging/deb/build-deb.sh aarch64-unknown-linux-musl    # arm64
#
# The binaries are fully static (musl), so one package installs on every Ubuntu
# release, whatever its glibc. They're linked with rust-lld, which ships with Rust, so
# no C toolchain is needed, even when cross-compiling. Needs the target installed:
# `rustup target add <target>`.
set -eu
# Package files must not be group- or world-writable, whatever the caller's umask.
umask 022

target=${1:?usage: build-deb.sh <rust-target>}
case $target in
    x86_64-unknown-linux-musl) arch=amd64 ;;
    aarch64-unknown-linux-musl) arch=arm64 ;;
    *) echo "build-deb.sh: unsupported target $target" >&2; exit 2 ;;
esac

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -n 1)
# Cargo pre-releases (1.0.0-rc1) must sort before the release in dpkg (1.0.0~rc1).
deb_version=$(echo "$version" | tr - '~')

linker_var=CARGO_TARGET_$(echo "$target" | tr 'a-z-' 'A-Z_')_LINKER
env "$linker_var=rust-lld" cargo build --manifest-path "$root/Cargo.toml" --release --locked --target "$target"

bin=$root/target/$target/release
out=$root/target/deb
stage=$out/paperweight_${deb_version}_$arch
rm -rf "$stage"

install -D -m 0755 "$bin/paperweight" "$stage/usr/bin/paperweight"
install -D -m 0755 "$bin/paperweight-build" "$stage/usr/bin/paperweight-build"
for unit in paperweight.service paperweight-build.service paperweight-build.timer; do
    install -D -m 0644 "$here/$unit" "$stage/usr/lib/systemd/system/$unit"
done
# The server's empty root (RootDirectory= in paperweight.service). systemd mounts the
# binary, the data directory and its own API filesystems onto these at start; shipping
# the mount points means dpkg owns them, instead of systemd creating them at runtime.
jail=$stage/usr/lib/paperweight/root
for dir in dev etc proc root run sys tmp usr/bin var/lib/paperweight var/tmp; do
    install -d -m 0755 "$jail/$dir"
done
install -m 0644 /dev/null "$jail/usr/bin/paperweight"
ln -s usr/bin "$jail/bin"

install -D -m 0644 "$root/LICENSE" "$stage/usr/share/doc/paperweight/copyright"
install -D -m 0644 "$root/README.md" "$stage/usr/share/doc/paperweight/README.md"

size=$(du -sk "$stage" | cut -f 1)
mkdir -p "$stage/DEBIAN"
for script in postinst prerm postrm; do
    install -m 0755 "$here/$script" "$stage/DEBIAN/$script"
done
sed -e "s/@VERSION@/$deb_version/" -e "s/@ARCH@/$arch/" -e "s/@SIZE@/$size/" \
    "$here/control" > "$stage/DEBIAN/control"

# xz rather than Ubuntu's default zstd, so the package also installs with older dpkg.
dpkg-deb --root-owner-group -Zxz --build "$stage" "$stage.deb"
rm -rf "$stage"
echo "$stage.deb"
