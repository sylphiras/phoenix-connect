// Sets up release signing for the generated Android project (run after `tauri android init`).
// Reads ANDROID_KEYSTORE (the .jks file, base64), ANDROID_KEYSTORE_PASSWORD and ANDROID_KEY_ALIAS.
// See apps/README.md for making a keystore.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const { ANDROID_KEYSTORE, ANDROID_KEYSTORE_PASSWORD, ANDROID_KEY_ALIAS } = process.env;
if (!ANDROID_KEYSTORE || !ANDROID_KEYSTORE_PASSWORD || !ANDROID_KEY_ALIAS) {
  console.log("No Android signing secrets; release builds stay unsigned.");
  process.exit(0);
}
const root = join(import.meta.dirname, "..", "src-tauri", "gen", "android");
const keystore = join(root, "release.jks");
writeFileSync(keystore, Buffer.from(ANDROID_KEYSTORE, "base64"));
writeFileSync(
  join(root, "keystore.properties"),
  `password=${ANDROID_KEYSTORE_PASSWORD}\nkeyAlias=${ANDROID_KEY_ALIAS}\nstoreFile=${keystore}\n`,
);

const gradle = join(root, "app", "build.gradle.kts");
let s = readFileSync(gradle, "utf8");
if (!s.includes('create("release")')) {
  if (!s.includes("import java.io.FileInputStream")) s = `import java.io.FileInputStream\n${s}`;
  s = s.replace(
    /\n(\s*)buildTypes \{/,
    `
$1signingConfigs {
$1    create("release") {
$1        val props = java.util.Properties()
$1        props.load(FileInputStream(rootProject.file("keystore.properties")))
$1        keyAlias = props["keyAlias"] as String
$1        keyPassword = props["password"] as String
$1        storeFile = file(props["storeFile"] as String)
$1        storePassword = props["password"] as String
$1    }
$1}
$1buildTypes {`,
  );
  s = s.replace(/getByName\("release"\) \{/, 'getByName("release") {\n            signingConfig = signingConfigs.getByName("release")');
  writeFileSync(gradle, s);
}
console.log("Android release signing is set up.");
