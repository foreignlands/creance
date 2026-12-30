#!/bin/sh
# Read the local APT index only. Source approval and installation belong
# to the system administrator. Never send private repository URLs to the UI.
set -eu
export LC_ALL=C
case "$#:${1-}" in
    0:) summary=no ;;
    1:--summary) summary=yes ;;
    *) exit 2 ;;
esac
policy=$(apt-cache policy creance:amd64)
if [ "$summary" = no ]; then printf '%s\n' "$policy"; fi
installed=$(printf '%s\n' "$policy" | awk '$1 == "Installed:" { print $2 }')
candidate=$(printf '%s\n' "$policy" | awk '$1 == "Candidate:" { print $2 }')
case "$installed" in
    ""|"(none)") echo "no installed creance deb, keep the original installation channel" >&2; exit 1 ;;
esac
for version in "$installed" "$candidate"; do
    if ! printf '%s' "$version" | awk 'NR!=1 || !/^[0-9]+\.[0-9]+\.[0-9]+$/ {exit 1} END{if (!NR) exit 1}'; then
        echo "missing or non-stable version, verify the installation channel" >&2
        exit 1
    fi
done
# --only-upgrade alone can reinstall identical versions if metadata differs.
if ! dpkg --compare-versions "$candidate" gt "$installed"; then
    if [ "$summary" = yes ]; then
        printf 'unchanged %s %s\n' "$installed" "$candidate"
    else
        echo "No newer candidate"
    fi
    exit 0
fi
plan=$(apt-get --simulate --no-remove --only-upgrade install "creance:amd64=$candidate")
if [ "$summary" = no ]; then printf '%s\n' "$plan"; fi
# Accept a single exact package transition. Leave other plans for manual review.
printf '%s\n' "$plan" | awk -v old="$installed" -v new="$candidate" '
    /^Inst / {n++; if (($2!="creance" && $2!="creance:amd64") || $3!="["old"]" || $4!="("new) bad=1}
    /^Remv / || /^Purg / || (/^Conf / && $2!="creance" && $2!="creance:amd64") {bad=1}
    END {exit bad || n!=1}
'
if [ "$summary" = yes ]; then printf 'upgrade %s %s\n' "$installed" "$candidate"; fi
