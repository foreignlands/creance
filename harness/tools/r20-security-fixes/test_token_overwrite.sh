#!/bin/sh
# Round-3 replacement for r19-security-layers/test_token_overwrite.sh, updated
# to the new per-port token filenames (F-134 at 316dd98).
#
# The round-2 script asserted the broken behavior: a second serve rewrote
# <profile>/serve-token and the still-running first serve then 403'd every CLI
# call reading that file. The fixed behavior is: serve writes
# <profile>/serve-token-<port>, the first serve's file is never clobbered, and
# the legacy serve-token is only written when absent. This wrapper keeps the old
# entry-point name and delegates to the full F-134 suite:
#   test_f134_tokens.sh BIN PORT_A PORT_B PROFILE_DIR
exec sh "$(dirname "$0")/test_f134_tokens.sh" "$@"
