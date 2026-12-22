#!/usr/bin/env bash
# يبني محركين: عادي (AVX2) ومتوافق مع المعالجات القديمة (SSE4.2).   ./build-engine.sh [fast|compat|gpu]
set -e; cd "$(dirname "$0")"
export PATH="/c/Program Files (x86)/Microsoft Visual Studio/2022/BuildTools/Common7/IDE/CommonExtensions/Microsoft/CMake/CMake/bin:$PATH"
export WHISPER_DONT_GENERATE_BINDINGS=1 GGML_NATIVE=OFF GGML_SSE42=ON GGML_CCACHE=OFF GGML_LLAMAFILE=ON
# cmake-rs على MSVC يُسقط أعلام التحسين، ودونها يصبح المحرك أبطأ بعشرات المرات
export CMAKE_C_FLAGS_RELEASE="/MT /O2 /Ob2 /DNDEBUG" CMAKE_CXX_FLAGS_RELEASE="/MT /O2 /Ob2 /DNDEBUG /EHsc /utf-8"
export MSYS2_ENV_CONV_EXCL="CMAKE_C_FLAGS_RELEASE;CMAKE_CXX_FLAGS_RELEASE"
v=ON; [ "$1" = compat ] && v=OFF
export GGML_AVX=$v GGML_AVX2=$v GGML_FMA=$v GGML_F16C=$v GGML_BMI2=$v
if [ "$1" = gpu ]; then # يحتاج Vulkan SDK؛ إن لم يُضبط VULKAN_SDK تُستخدم نسخة محلية في .tools/vk
  F="--features gpu"; export VULKAN_SDK="${VULKAN_SDK:-$(cygpath -m "$PWD/.tools/vk/Library")}"; export PATH="$(cygpath "$VULKAN_SDK")/bin:$PATH"
fi
# whisper-rs-sys ينسخ المصدر مرة واحدة، فيُحذف ناتجه إذا تغيّر vendor بعد آخر بناء
X="target/$1/release/mufarregh-engine.exe"; [ -f "$X" ] && [ -n "$(find vendor -newer "$X" -type f -print -quit)" ] && rm -rf target/"$1"/release/build/whisper-rs-sys-* || true
cargo build --release -p mufarregh-engine --target-dir "target/$1" $F
