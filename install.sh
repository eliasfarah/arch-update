#!/bin/sh
set -eu

project_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
bin_dir="$HOME/.local/bin"
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
cache_dir="${XDG_CACHE_HOME:-$HOME/.cache}/arch-update-center"
icon_name="io.github.farah.archupdatecenter"
extension_uuid="arch-update-center-indicator@eliasfarah.github.io"
extension_source="$project_dir/gnome-extension/$extension_uuid"
extension_dir="$data_dir/gnome-shell/extensions/$extension_uuid"

cd "$project_dir"
command -v desktop-file-edit >/dev/null || { echo "Instale desktop-file-utils para continuar." >&2; exit 1; }
cargo build --release --locked --target-dir "$project_dir/target"
install -d "$bin_dir"
staged=$(mktemp "$bin_dir/.arch-update-center.XXXXXX")
trap 'rm -f "$staged"' EXIT
install -m755 target/release/arch-update-center "$staged"
mv -f "$staged" "$bin_dir/arch-update-center"
install -d -m700 "$cache_dir"
install -Dm644 "$project_dir/data/icons/hicolor/scalable/apps/$icon_name.svg" \
  "$data_dir/icons/hicolor/scalable/apps/$icon_name.svg"
install -Dm644 "$project_dir/arch-update-center.desktop" \
  "$data_dir/applications/arch-update-center.desktop"

desktop-file-edit --set-key=Exec --set-value="\"$bin_dir/arch-update-center\"" \
  "$data_dir/applications/arch-update-center.desktop"

install -Dm644 "$extension_source/metadata.json" "$extension_dir/metadata.json"
install -Dm644 "$extension_source/extension.js" "$extension_dir/extension.js"

if command -v gnome-extensions >/dev/null 2>&1; then
  extension_version=$(sed -n 's/.*"version": *\([0-9]*\).*/\1/p' "$extension_source/metadata.json")
  gnome-extensions enable "$extension_uuid" >/dev/null 2>&1 || true
  extension_status=$(LC_ALL=C gnome-extensions info "$extension_uuid" 2>/dev/null || true)
  if printf '%s\n' "$extension_status" | grep -q 'State: ACTIVE' && \
     printf '%s\n' "$extension_status" | grep -q "Version: $extension_version$"; then
    printf 'Extensão GNOME ativada.\n'
  else
    gjs -c '
      const settings = new imports.gi.Gio.Settings({schema_id: "org.gnome.shell"});
      const enabled = settings.get_strv("enabled-extensions");
      if (!enabled.includes(ARGV[0])) {
          settings.set_strv("enabled-extensions", [...enabled, ARGV[0]]);
          imports.gi.Gio.Settings.sync();
      }
    ' "$extension_uuid"
    printf 'Extensão marcada para ativação; talvez seja necessário iniciar uma nova sessão do GNOME.\n'
  fi
else
  printf 'Extensão instalada; ative-a pelo app Extensões do GNOME.\n'
fi

printf 'Instalado. Procure “Central de atualizações do Arch” no menu de aplicativos.\n'
