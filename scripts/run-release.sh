#!/usr/bin/env bash
# Builds the game in release, starts a local galaxy server if none is listening, then the game.
# The server stops when the game window closes. The same as run-release.ps1, for Linux and macOS.
#
#   ./scripts/run-release.sh                 build, then play
#   ./scripts/run-release.sh --skip-build    play the build already made
#   ./scripts/run-release.sh --clients 2     two game windows on the same galaxy

set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

skip_build=false
clients=1
while [[ $# -gt 0 ]]; do
    case "$1" in
        --skip-build | -SkipBuild) skip_build=true ;;
        --clients | -Clients)
            shift
            [[ ${1-} =~ ^[1-9][0-9]*$ ]] || { echo "--clients needs a number" >&2; exit 1; }
            clients=$1
            ;;
        -h | --help) sed -n '2,7p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "unknown option $1" >&2; exit 1 ;;
    esac
    shift
done

port=7777
server_exe=target/release/mmo-server
client_exe=target/release/mmo-client
log=target/server.log
err_log=target/server.err.log

cyan=$'\e[36m' yellow=$'\e[33m' reset=$'\e[0m'
say() { echo "${cyan}==> $*${reset}"; }

# Whether something accepts connections on the port (bash's own /dev/tcp: no ss or nc needed).
listening() { (exec 3<>"/dev/tcp/127.0.0.1/$port") 2>/dev/null; }

if ! $skip_build; then
    say 'building in release (the first build takes several minutes)'
    cargo build --workspace --release
fi

server=
games=()
cleanup() {
    # The odd expansion keeps bash 3 (macOS) quiet about an empty array under set -u.
    for g in ${games[@]+"${games[@]}"}; do
        kill "$g" 2>/dev/null || true
    done
    if [[ -n $server ]] && kill -0 "$server" 2>/dev/null; then
        say 'stopping the galaxy server'
        kill "$server" 2>/dev/null || true
        wait "$server" 2>/dev/null || true
    fi
}
trap cleanup EXIT
trap 'exit 130' INT TERM

if listening; then
    echo "${yellow}==> a galaxy server already listens on $port, using it${reset}"
else
    say "starting the galaxy server, logging to $log"
    "$server_exe" >"$log" 2>"$err_log" &
    server=$!
    deadline=$((SECONDS + 15))
    until listening; do
        if ! kill -0 "$server" 2>/dev/null; then
            echo "the server stopped at once, see $log and $err_log" >&2
            server=
            exit 1
        fi
        if ((SECONDS > deadline)); then
            echo "the server never listened on $port, see $log" >&2
            exit 1
        fi
        sleep 0.15
    done
fi

say 'starting the game'
for ((n = 1; n <= clients; n++)); do
    "$client_exe" --server "ws://127.0.0.1:$port/ws" &
    games+=($!)
done
wait "${games[@]}"
