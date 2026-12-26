#!/bin/bash
set -euo pipefail

android_root=$(cd "$(dirname "$0")" && pwd)
sdk_dir=${ANDROID_SDK_ROOT:-${ANDROID_HOME:-"$HOME/Library/Android/sdk"}}
jdk_dir=${JAVA_HOME:-/opt/homebrew/opt/openjdk@21/libexec/openjdk.jdk/Contents/Home}
tools_dir="$sdk_dir/build-tools/34.0.0"
platform_jar="$sdk_dir/platforms/android-34/android.jar"
versions="$android_root/.build"
source_root="$android_root/app/src/main"

mkdir -p "$versions"
staging=$(mktemp -d "$versions/package.XXXXXX")
trap 'rm -rf "$staging"' EXIT
mkdir -p "$staging/classes" "$staging/dex" "$staging/assets"

cp -R "$source_root/assets/." "$staging/assets/"
"$tools_dir/aapt2" compile --dir "$source_root/res" -o "$staging/resources.zip"
"$tools_dir/aapt2" link -I "$platform_jar" --manifest "$source_root/AndroidManifest.xml" \
    -0 wdh -A "$staging/assets" -o "$staging/unsigned.apk" "$staging/resources.zip"

for file in "$source_root/aidl/com/wazemod/api/"*.aidl; do
    "$tools_dir/aidl" "-p$sdk_dir/platforms/android-34/framework.aidl" "-I$source_root/aidl" "-o$staging/generated" "$file"
done
"$jdk_dir/bin/javac" --release 8 -classpath "$platform_jar" -d "$staging/classes" \
    "$source_root/java/vn/waydial/app/"*.java "$staging/generated/com/wazemod/api/"*.java
"$jdk_dir/bin/jar" cf "$staging/classes.jar" -C "$staging/classes" .
r8_jar="$versions/r8-8.10.24.jar"
if [[ ! -s "$r8_jar" ]]; then
    curl -fLsS 'https://dl.google.com/dl/android/maven2/com/android/tools/r8/8.10.24/r8-8.10.24.jar' \
        -o "$staging/r8.jar"
    mv "$staging/r8.jar" "$r8_jar"
fi
"$jdk_dir/bin/java" -cp "$r8_jar" com.android.tools.r8.D8 --min-api 26 --lib "$platform_jar" \
    --output "$staging/dex" "$staging/classes.jar"
zip -jq "$staging/unsigned.apk" "$staging/dex/classes.dex"
"$tools_dir/zipalign" -p -f 4 "$staging/unsigned.apk" "$staging/aligned.apk"

keystore="$versions/debug.keystore"
if [[ ! -f "$keystore" ]]; then
    "$jdk_dir/bin/keytool" -genkeypair -keystore "$keystore" -storepass android \
        -alias androiddebugkey -keypass android -keyalg RSA -keysize 2048 \
        -validity 10000 -dname 'CN=WayDial Android Debug,O=Android,C=US' >/dev/null
fi
JAVA_HOME="$jdk_dir" "$tools_dir/apksigner" sign --ks "$keystore" --ks-pass pass:android \
    --out "$staging/WayDial-debug.apk" "$staging/aligned.apk"
JAVA_HOME="$jdk_dir" "$tools_dir/apksigner" verify --verbose "$staging/WayDial-debug.apk"
mv "$staging/WayDial-debug.apk" "$android_root/WayDial-debug.apk"
printf '%s\n' "$android_root/WayDial-debug.apk"
