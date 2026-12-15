#!/bin/sh
# Installs a new MMO build on a machine already set up for it (deploy/setup.sh, once). It
# runs as root, from the directory the archive was unpacked into, called by deploy/deploy.sh.
#
# It replaces two things and nothing else: the server binary and the web client, then restarts
# the service. It never touches the user, the systemd unit, the Apache configuration or the TLS
# certificate: when one of them is missing it stops and says so, rather than creating it. The
# galaxy's save (/home/project-mmo/data) is never touched: a deployment keeps every player.
#
# A deployment restarts the server, which drops everyone connected.
set -eu

NAME=project-mmo
HOME_DIR=/home/$NAME
WEB_DIR=/var/www/html/mmo
# The old address: emptied (the pages moved), kept so its redirect works (deploy/setup.sh).
OLD_DIR=/var/www/html/$NAME
SERVICE=$NAME.service
BINARY=mmo-server

say() { echo "==> $1"; }
die() {
    echo "error: $1" >&2
    echo "       this machine is not set up for $NAME yet: run deploy/setup.sh on it (docs/deploy.md)" >&2
    exit 1
}

say "checking the machine"
id "$NAME" >/dev/null 2>&1 || die "there is no $NAME user"
[ -d "$HOME_DIR" ] || die "there is no $HOME_DIR"
[ -d "$WEB_DIR" ] || die "there is no $WEB_DIR"
systemctl cat "$SERVICE" >/dev/null 2>&1 || die "$SERVICE is not installed"

# The binary cannot be overwritten while it runs, but it can be replaced: a rename swaps the
# directory entry and leaves the running process on the old file until it restarts.
say "installing the game server"
install -o "$NAME" -g "$NAME" -m 755 "$BINARY" "$HOME_DIR/$BINARY.new"
mv -f "$HOME_DIR/$BINARY.new" "$HOME_DIR/$BINARY"

# Before the web client, so a page loading finds a server that speaks its protocol.
say "restarting the service"
systemctl restart "$SERVICE"

# Swapped in whole, so nobody loading the page gets half a module.
say "installing the web client"
rm -rf "$WEB_DIR.new" "$WEB_DIR.old"
cp -r web "$WEB_DIR.new"
chown -R root:root "$WEB_DIR.new"
chmod -R a+rX "$WEB_DIR.new"
mv "$WEB_DIR" "$WEB_DIR.old"
mv "$WEB_DIR.new" "$WEB_DIR"
rm -rf "$WEB_DIR.old"
if [ -d "$OLD_DIR" ] && [ -n "$(ls -A "$OLD_DIR")" ]; then
    say "emptying the old $OLD_DIR"
    find "$OLD_DIR" -mindepth 1 -delete
fi

# The unit restarts on failure, so a binary that dies on startup looks alive for a moment: give it
# two seconds to fall over, or a broken build passes for a good deployment.
sleep 2
systemctl is-active --quiet "$SERVICE" || {
    journalctl -u "$SERVICE" -n 30 --no-pager >&2
    echo "error: $SERVICE is not running" >&2
    exit 1
}
say "done"
