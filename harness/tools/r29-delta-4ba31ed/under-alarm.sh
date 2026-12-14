#!/bin/sh
# Runs "$@" with a wall-clock alarm: perl arms SIGALRM (survives exec), so a
# hung test run cannot wedge the mutation loop. Usage: sh under-alarm.sh <sec> <cmd...>
set -eu
sec=${1:?seconds}
shift
exec perl -e 'alarm shift @ARGV; exec @ARGV' "$sec" "$@"
