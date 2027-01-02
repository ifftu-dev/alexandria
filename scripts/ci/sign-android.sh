#!/usr/bin/env bash
#
# Sign the unsigned APK and AAB of a release build, in place, and check who
# signed them.
#
#   sign-android.sh OUTPUTS_DIR KEYSTORE [CERT_SHA256]
#
# OUTPUTS_DIR is Gradle's app/build/outputs. ANDROID_KEYSTORE_PASSWORD (for the
# store and the key) and ANDROID_KEY_ALIAS name the key, and
# ANDROID_BUILD_TOOLS the directory with zipalign and apksigner. Both files
# must end up signed by the certificate with SHA-256 CERT_SHA256, or by the
# keystore's own one when it is not given.
#
# The APK keeps the 16 KB page alignment Gradle gives it and takes an APK
# Signature Scheme v2 signature, as Gradle would make. Play takes a JAR-signed
# bundle.
set -euo pipefail

outputs="$1"
keystore="$2"
expected="${3:-}"
unsigned="$outputs/apk/universal/release/app-universal-release-unsigned.apk"
apk="$outputs/apk/universal/release/app-universal-release.apk"
aab="$outputs/bundle/universalRelease/app-universal-release.aab"

for file in "$unsigned" "$aab"; do
  if [ ! -f "$file" ]; then
    echo "The release build did not produce $file." >&2
    exit 1
  fi
done

# The SHA-256 fingerprints in keytool's output, as lower-case hex.
fingerprints() { sed -n 's/^.*SHA256: *//p' | tr -d ':\r' | tr 'A-F' 'a-f'; }
# A signer's own certificate comes first in its chain.
own_certificate() { fingerprints | sed -n 1p; }
# The own certificate of every signer, so two signers never equal one.
signers() { awk '/^Signer #/ { own = 1 } own && /SHA256:/ { print; own = 0 }' | fingerprints; }

own=$(keytool -list -v -keystore "$keystore" -alias "$ANDROID_KEY_ALIAS" \
  -storepass:env ANDROID_KEYSTORE_PASSWORD | own_certificate)
expected="${expected:-$own}"
if [ "$own" != "$expected" ]; then
  echo "The keystore holds certificate $own, not $expected." >&2
  exit 1
fi

"$ANDROID_BUILD_TOOLS/zipalign" -f -P 16 4 "$unsigned" "$apk"
"$ANDROID_BUILD_TOOLS/apksigner" sign --ks "$keystore" --ks-key-alias "$ANDROID_KEY_ALIAS" \
  --ks-pass env:ANDROID_KEYSTORE_PASSWORD --key-pass env:ANDROID_KEYSTORE_PASSWORD \
  --v3-signing-enabled false --v4-signing-enabled false "$apk"
rm "$unsigned"
jarsigner -keystore "$keystore" -storepass:env ANDROID_KEYSTORE_PASSWORD \
  -keypass:env ANDROID_KEYSTORE_PASSWORD -digestalg SHA-256 \
  "$aab" "$ANDROID_KEY_ALIAS" >/dev/null

"$ANDROID_BUILD_TOOLS/zipalign" -c -P 16 4 "$apk"
apk_signer=$("$ANDROID_BUILD_TOOLS/apksigner" verify --print-certs "$apk" |
  sed -n 's/^.*certificate SHA-256 digest: //p')
verified=$(jarsigner -verify "$aab" || true)
case "$verified" in
  *'jar verified.'*) ;;
  *) echo "The AAB signature does not verify: $verified" >&2; exit 1 ;;
esac
aab_signer=$(keytool -printcert -jarfile "$aab" | signers)
for signer in "$apk_signer" "$aab_signer"; do
  if [ "$signer" != "$expected" ]; then
    echo "Signed by ${signer:-nobody}, expected only $expected." >&2
    exit 1
  fi
done
echo "Signed the APK and the AAB with certificate $expected."
