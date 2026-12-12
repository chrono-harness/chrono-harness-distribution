#!/bin/sh
case "$(/usr/bin/uname -sm)" in
    'Linux x86_64') asset=chrono-distribution-linux-x86_64 ;;
    'Linux aarch64') asset=chrono-distribution-linux-aarch64 ;;
    'Darwin arm64') asset=chrono-distribution-macos-aarch64 ;;
    *) echo 'Unsupported installation platform.' >&2; exit 1 ;;
esac
script=$(/bin/realpath -- "$0") || exit $?
installer=${script%/*}/installer
CHRONO_PUBLIC_SH_ENTRY=$0 exec "$installer/$asset" install-mise --host-root . --request-root "$installer" --request request.json
