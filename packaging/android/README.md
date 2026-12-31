# Android releases

Run **Actions → Remote build → android-arm64** to download a test APK from the workflow artifacts. It uses the runner's debug key and the separate package `com.cradiy.rovar.ci`. Different runners can use different debug keys.

Local `just build-android` builds use the production package ID with a debug key. Export or sync local documents before switching from a local debug build to a release signed with a different key.

## Set up signing for GitHub Releases

Use the existing app signing key for updates to `com.cradiy.rovar`. The workflow expects a keystore with one private key and the same password for the key and store. For the first release only, generate a key outside the checkout. Keep an offline backup of the keystore and password.

```sh
umask 077
keytool -genkeypair -storetype PKCS12 -keystore "$HOME/rovar-release.p12" \
  -alias rovar -keyalg RSA -keysize 3072 -validity 10000
```

In **Settings → Environments**, create `android-release`. Restrict deployments to tags matching `v*` and limit who can push those tags. From the repository root, use the GitHub CLI to set the two environment secrets. Enter the keystore password at the prompt.

```bash
set -o pipefail
store="$HOME/rovar-release.p12"
base64 < "$store" | tr -d '\n' | gh secret set ANDROID_KEYSTORE_BASE64 --env android-release
gh secret set ANDROID_KEYSTORE_PASSWORD --env android-release
```

Set the public certificate fingerprint as a **repository variable** to enable Android releases. Use the alias in your keystore.

```bash
set -o pipefail
store="$HOME/rovar-release.p12"
fingerprint=$(keytool -exportcert -alias rovar -keystore "$store" |
  openssl x509 -inform DER -noout -fingerprint -sha256 | cut -d= -f2) &&
  gh variable set ANDROID_CERT_SHA256 --body "$fingerprint"
```

Push a `v<version>` tag matching the workspace version. The signing job checks the APK and its signing certificate before the release draft receives `Rovar-<version>-android-arm64.apk` and its checksum. The Android `versionCode` follows the Remote build run number. Rerunning the same workflow run keeps that number.

If the fingerprint is unset, the release skips Android. Once enabled, a missing key, a wrong password or a certificate mismatch blocks the draft.
