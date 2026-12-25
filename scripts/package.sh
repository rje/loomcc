#!/bin/sh
# Builds loomcc and loomcc-emu for TARGET... and packs them:
#     scripts/package.sh NAME TARGET...
# makes dist/loomcc-VERSION-NAME.tar.gz (.zip for Windows). Several macOS
# targets become one universal binary.
set -eu
cd "$(dirname "$0")/.."
name=$1
shift
version=$(sed -n 's/^version = "\(.*\)"/\1/p' crates/driver/Cargo.toml)
dir=loomcc-$version-$name
rm -rf "dist/$dir"
mkdir -p "dist/$dir/pvsneslib" "dist/$dir/docs"
for target; do
  cargo build --release --locked -p loomcc -p loomcc-emu --target "$target"
done
for bin in loomcc loomcc-emu; do
  case $name in
    macos*)
      set -- "$@"
      files=
      for target; do files="$files target/$target/release/$bin"; done
      # shellcheck disable=SC2086
      lipo -create -output "dist/$dir/$bin" $files
      ;;
    windows*) cp "target/$1/release/$bin.exe" "dist/$dir/" ;;
    *) cp "target/$1/release/$bin" "dist/$dir/" ;;
  esac
done
cp pvsneslib/loomcc_rules "dist/$dir/pvsneslib/"
cp docs/PVSNESLIB.md docs/STANDALONE.md "dist/$dir/docs/"
cp -r examples "dist/$dir/"
cp README.md CHANGELOG.md LICENSE "dist/$dir/"
scripts/licenses.sh > "dist/$dir/LICENSES-dependencies.txt"
cd dist
case $name in
  windows*) 7z a -bso0 "$dir.zip" "$dir" ;;
  *) tar czf "$dir.tar.gz" "$dir" ;;
esac
rm -rf "$dir"
ls -l
