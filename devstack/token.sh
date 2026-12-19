#!/bin/bash
# prints a token (valid 24 h) of the superuser (or of the sub given as argument); creates the key pair on first use
. "$(dirname "$0")/env.sh"
[ -f "$RAOA_DIR/jwt-private.pem" ] || { openssl genrsa -out "$RAOA_DIR/jwt-private.pem" 2048 2>/dev/null; openssl rsa -in "$RAOA_DIR/jwt-private.pem" -pubout -out "$RAOA_DIR/jwt-public.pem" 2>/dev/null; }
node "$DEVSTACK/token.mjs" "${1:-$SUPERUSER_SUB}" "$RAOA_DIR/jwt-private.pem"
