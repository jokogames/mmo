#!/bin/sh
# Sets a machine up for MMO, once, as root, beside whatever else it serves. Idempotent: run it again and it changes nothing that is
# already right. `--dry-run` says what it would do and does nothing.
#
# It makes, if missing:
#   the project-mmo system user and its home       /home/project-mmo (the galaxy's save in data/)
#   the web directory                               /var/www/html/mmo (the site at /mmo/)
#   the old web directory, kept empty               /var/www/html/project-mmo (so the site's Rails app,
#                                                   which takes every path without a folder there,
#                                                   leaves /project-mmo/ to Apache's redirect)
#   the systemd unit, on the loopback, port 8082    /etc/systemd/system/project-mmo.service
#   the Apache configuration                        /etc/apache2/project-mmo.conf
#   one Include line in the TLS virtual host, before any `ProxyPass /` of the site's own, which
#   would otherwise take /mmo
#
# The virtual host is backed up beside itself first, Apache's configuration is tested before it is
# reloaded, and put back as it was if the test fails: a broken configuration there would take
# down every site on the machine. It never touches TLS, never installs or upgrades anything; it
# enables Apache's proxy modules when they are off (a2enmod), as the WebSocket needs them.
set -eu

NAME=project-mmo
PORT=${PORT:-8082}
HOME_DIR=/home/$NAME
SLUG=mmo
WEB_DIR=/var/www/html/$SLUG
OLD_DIR=/var/www/html/$NAME
UNIT=/etc/systemd/system/$NAME.service
CONF=/etc/apache2/$NAME.conf
DRY=false
[ "${1:-}" = "--dry-run" ] && DRY=true
# The TLS virtual host: VHOST=... when given, else certbot's default one, else the one enabled site
# that listens on 443 (as certbot leaves it: <domain>-le-ssl.conf).
if [ -z "${VHOST:-}" ]; then
    VHOST=/etc/apache2/sites-available/000-default-le-ssl.conf
    if [ ! -f "$VHOST" ]; then
        found=$(grep -l "<VirtualHost[^>]*:443" /etc/apache2/sites-enabled/* 2>/dev/null || true)
        [ "$(echo "$found" | grep -c .)" = 1 ] || {
            echo "error: cannot tell which virtual host serves HTTPS; give it as VHOST=/etc/apache2/sites-available/<file>" >&2
            echo "candidates: ${found:-none}" >&2; exit 1; }
        VHOST=$(readlink -f "$found")
    fi
fi
[ -f "$VHOST" ] || { echo "error: $VHOST does not exist" >&2; exit 1; }
if [ ! -f "/etc/systemd/system/$NAME.service" ] && command -v ss >/dev/null && ss -ltn | grep -q "127.0.0.1:$PORT \|\*:$PORT \|0.0.0.0:$PORT "; then
    echo "error: port $PORT is taken on this machine; run again with PORT=<a free port>" >&2; exit 1
fi

say() { echo "==> $1"; }
run() { if $DRY; then echo "    would: $*"; else "$@"; fi; }

if ! id "$NAME" >/dev/null 2>&1; then
    say "creating the $NAME user"
    run useradd --system --create-home --home-dir "$HOME_DIR" --shell /usr/sbin/nologin "$NAME"
fi
if [ ! -d "$HOME_DIR/data" ]; then
    say "creating $HOME_DIR/data"
    run install -d -o "$NAME" -g "$NAME" -m 750 "$HOME_DIR/data"
fi
if [ ! -d "$WEB_DIR" ]; then
    say "creating $WEB_DIR"
    run install -d -m 755 "$WEB_DIR"
fi
if [ ! -d "$OLD_DIR" ]; then
    say "creating $OLD_DIR"
    run install -d -m 755 "$OLD_DIR"
fi

unit_text="[Unit]
Description=MMO galaxy server
After=network.target

[Service]
User=$NAME
Group=$NAME
WorkingDirectory=$HOME_DIR
ExecStart=$HOME_DIR/mmo-server --host 127.0.0.1 --port $PORT --data $HOME_DIR/data --galaxy-id galaxy-0
Restart=on-failure
RestartSec=2
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=strict
ReadWritePaths=$HOME_DIR

[Install]
WantedBy=multi-user.target
"
if [ ! -f "$UNIT" ] || [ "$(cat "$UNIT")" != "$(printf '%s' "$unit_text")" ]; then
    say "writing $UNIT"
    if $DRY; then echo "    would write the unit"; else
        printf '%s' "$unit_text" > "$UNIT"
        systemctl daemon-reload
        # Enabled to start with the machine; started by the first deployment, which brings the binary.
        systemctl enable "$NAME.service"
    fi
fi

conf_text="# MMO, at /$SLUG/: its landing page, and the game at /$SLUG/play/, served from
# $WEB_DIR; its server's WebSocket beside the game, at /$SLUG/play/ws. The old address /$NAME/
# redirects there, but its WebSockets (play/ws, and ws from before the game moved to play/) still
# reach the server, for the games already installed or open. Included from the :443 virtual host
# BEFORE the site's own proxy, whose \`ProxyPass /\` would otherwise take it (deploy/setup.sh).
ProxyPass /$SLUG/play/ws http://127.0.0.1:$PORT/ws upgrade=websocket
ProxyPass /$NAME/play/ws http://127.0.0.1:$PORT/ws upgrade=websocket
ProxyPass /$NAME/ws http://127.0.0.1:$PORT/ws upgrade=websocket
ProxyPass /$SLUG !
ProxyPass /$NAME !
Alias /$SLUG $WEB_DIR
RedirectMatch permanent \"^/$NAME(?!/play/ws|/ws)(/.*)?\$\" \"/$SLUG\$1\"
<Directory \"$WEB_DIR\">
	Options -Indexes
	AllowOverride None
	Require all granted
	AddType application/wasm .wasm
</Directory>
"
conf_changed=false
if [ ! -f "$CONF" ] || [ "$(cat "$CONF")" != "$(printf '%s' "$conf_text")" ]; then
    say "writing $CONF"
    if $DRY; then echo "    would write the Apache configuration"; else
        [ -f "$CONF" ] && cp -p "$CONF" "$CONF.before"
        printf '%s' "$conf_text" > "$CONF"
        conf_changed=true
    fi
fi

# The WebSocket is carried by mod_proxy and mod_proxy_http (upgrade=websocket): a site serving
# only files may have them off, and then Apache refuses `ProxyPass`.
modules_added=false
for module in proxy proxy_http; do
    if [ ! -e "/etc/apache2/mods-enabled/$module.load" ]; then
        say "enabling Apache's $module module"
        run a2enmod -q "$module"
        modules_added=true
    fi
done

include="Include $CONF"
if ! grep -qF "$include" "$VHOST"; then
    say "adding the Include to $VHOST"
    # Before the site's own `ProxyPass /` when there is one, else before the end of the host.
    anchor='^[[:space:]]*ProxyPass[[:space:]]\+/[[:space:]]'
    grep -q "$anchor" "$VHOST" || anchor='</VirtualHost>'
    if $DRY; then echo "    would add '$include' before the line matching '$anchor'"; else
        backup="$VHOST.before-$NAME.$(date +%Y%m%d-%H%M%S)"
        cp -p "$VHOST" "$backup"
        sed -i "\|$anchor|i $include" "$VHOST"
        if test_output=$(apache2ctl configtest 2>&1); then
            systemctl reload apache2
            modules_added=false
            conf_changed=false
            say "Apache reloaded (the virtual host before is kept as $backup)"
        else
            cp -p "$backup" "$VHOST"
            echo "$test_output" >&2
            echo "error: Apache refused the configuration; the virtual host is back as it was" >&2
            exit 1
        fi
    fi
fi
# Modules enabled, or the configuration rewritten, on a machine whose Include was already there: a
# reload takes them in. A rewritten configuration Apache refuses is put back as it was.
if { $modules_added || $conf_changed; } && ! $DRY; then
    if test_output=$(apache2ctl configtest 2>&1); then
        systemctl reload apache2
        say "Apache reloaded"
    elif $conf_changed; then
        if [ -f "$CONF.before" ]; then mv -f "$CONF.before" "$CONF"; else rm -f "$CONF"; fi
        echo "$test_output" >&2
        echo "error: Apache refused the new $CONF; it is back as it was" >&2
        exit 1
    fi
fi
rm -f "$CONF.before"
say "set up"
