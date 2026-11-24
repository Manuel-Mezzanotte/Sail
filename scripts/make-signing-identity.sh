#!/bin/bash
# Makes «Sail Local», a code-signing certificate of this Mac's own, in the
# login keychain. scripts/install.sh signs with it when it is there: the
# signature then stays the same from one install to the next, and macOS
# stops asking again for the camera, the microphone and the location.
#
# Run it once, yourself: macOS asks for the keychain's password, and then
# whether to trust the certificate for code signing.
set -euo pipefail

NAME="Sail Local"
if security find-identity -v -p codesigning | grep -q "\"$NAME\""; then
    echo "«${NAME}» c'è già."
    exit 0
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cat > "$work/openssl.cnf" <<CONF
[req]
distinguished_name = name
x509_extensions = extensions
prompt = no
[name]
CN = $NAME
[extensions]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
CONF
openssl req -x509 -newkey rsa:2048 -nodes -days 3650 \
    -keyout "$work/key.pem" -out "$work/cert.pem" -config "$work/openssl.cnf"
password=$(openssl rand -hex 16)
openssl pkcs12 -export -legacy -inkey "$work/key.pem" -in "$work/cert.pem" \
    -name "$NAME" -out "$work/identity.p12" -passout "pass:$password"
security import "$work/identity.p12" -k ~/Library/Keychains/login.keychain-db \
    -P "$password" -T /usr/bin/codesign
security add-trusted-cert -r trustRoot -p codeSign -k ~/Library/Keychains/login.keychain-db "$work/cert.pem"
echo "«${NAME}» è pronto: scripts/install.sh lo userà da ora."
