# Only the new managed client on the guest's Openbox desktop. Older
# channels return no backend. Leave system packages and their defaults alone.
if [ "$desktop_exec" = /var/lib/creance-desktops/claude-desktop/launch ] &&
   [ "$(sh /usr/local/bin/creance-oauth keyring)" = gnome-libsecret ]; then
    set -- --password-store=gnome-libsecret
    # xdg-open and GIO need handlers in both directions. Append a private
    # search path for this process tree. Never edit the user's mimeapps.list.
    runtime=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}
    links=$(mktemp -d "$runtime/creance-links.XXXXXXXX") || exit 1
    apps="$links/applications"
    mkdir "$apps" || exit 1
    cat >"$apps/creance-browser.desktop" <<'BROWSER_ENTRY' || exit 1
[Desktop Entry]
Type=Application
NoDisplay=true
Name=Guest Browser
Exec=/usr/local/bin/creance-browser %u
MimeType=x-scheme-handler/http;x-scheme-handler/https;
BROWSER_ENTRY
    cat >"$apps/creance-claude.desktop" <<'CLAUDE_ENTRY' || exit 1
[Desktop Entry]
Type=Application
NoDisplay=true
Name=Claude Desktop
Exec=/var/lib/creance-desktops/claude-desktop/launch --password-store=gnome-libsecret %u
MimeType=x-scheme-handler/claude;
CLAUDE_ENTRY
    cat >"$apps/mimeinfo.cache" <<'HANDLERS' || exit 1
[MIME Cache]
x-scheme-handler/http=creance-browser.desktop;
x-scheme-handler/https=creance-browser.desktop;
x-scheme-handler/claude=creance-claude.desktop;
HANDLERS
    export XDG_DATA_DIRS="${XDG_DATA_DIRS:-/usr/local/share:/usr/share}:$links"
fi
