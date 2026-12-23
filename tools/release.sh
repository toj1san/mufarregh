#!/usr/bin/env bash
# ينشر إصدارًا جديدًا يصل إلى المستخدمين تلقائيًا من داخل التطبيق.
# قبل التشغيل: ارفع رقم version في app/tauri.conf.json وapp/Cargo.toml، وسجّل التغييرات في git.
#   bash tools/release.sh "ما الجديد" [--prerelease]
set -euo pipefail; cd "$(dirname "$0")/.."
export TAURI_SIGNING_PRIVATE_KEY="$(cat "${MUFARREGH_KEY:-$HOME/.tauri/mufarregh.key}")" TAURI_SIGNING_PRIVATE_KEY_PASSWORD="${MUFARREGH_KEY_PASSWORD:-}"
V=$(python -c "import json;print(json.load(open('app/tauri.conf.json',encoding='utf-8'))['version'])")
[ -z "$(git status --porcelain)" ] || { echo "توجد تغييرات غير مسجلة في git"; exit 1; }
for v in fast compat gpu; do bash build-engine.sh $v; done
for v in fast compat; do bash build-nano.sh $v; done
cp target/fast/release/mufarregh-engine.exe app/resources/
for v in compat gpu; do cp target/$v/release/mufarregh-engine.exe app/resources/mufarregh-engine-$v.exe; done
cargo test --release -p mufarregh
T=.tools/tauri/node_modules/@tauri-apps/cli/tauri.js; [ -f $T ] || npm i --prefix .tools/tauri @tauri-apps/cli@2
(cd app && node ../$T build --bundles nsis)
O=target/release/bundle/nsis/Mufarregh_${V}_x64-setup.exe; D=target/publish; mkdir -p $D
cp "$O" $D/Mufarregh-Setup.exe
V=$V N="$1" SIG="$(cat "$O.sig")" python - > $D/latest.json <<'P'
import json, os, datetime
v = os.environ["V"]
print(json.dumps({"version": v, "notes": os.environ["N"], "pub_date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
  "platforms": {"windows-x86_64": {"signature": os.environ["SIG"], "url": f"https://github.com/toj1san/mufarregh/releases/download/v{v}/Mufarregh-Setup.exe"}}}))
P
[ "${2:-}" = --build-only ] && exit 0
git push origin main
printf '<div dir="rtl">\n\n%s\n\nحمّل **Mufarregh-Setup.exe** من الأسفل وافتحه. من لديه الإصدار 2.1 أو أحدث يصله التحديث من داخل التطبيق.\n\n</div>\n\nSHA-256: `%s`\n' "$1" "$(sha256sum $D/Mufarregh-Setup.exe | cut -c1-64)" > $D/notes.md
gh release create "v$V" $D/Mufarregh-Setup.exe $D/latest.json --target main --title "مفرّغ $V" --notes-file $D/notes.md ${2:-}
