#!/usr/bin/env bash
# يبني مكتبة النموذج السريع (transcribe.cpp) للمعالجات الحديثة والقديمة.   ./build-nano.sh fast|compat
set -e; cd "$(dirname "$0")"
export PATH="/c/Program Files (x86)/Microsoft Visual Studio/2022/BuildTools/Common7/IDE/CommonExtensions/Microsoft/CMake/CMake/bin:$PATH"
REV=fcdf11ce393741db1bf7a84c9d3b6d74c6684866; SRC=target/nano-src
if [ ! -f $SRC/.patched ] || [ engine/nano/changes.patch -nt $SRC/.patched ]; then
  [ -d $SRC/.git ] || git clone -q --config core.autocrlf=false https://github.com/handy-computer/transcribe.cpp $SRC
  git -C $SRC checkout -q -f $REV; git -C $SRC apply "$PWD/engine/nano/changes.patch"; touch $SRC/.patched
fi
v=ON; n=nano.dll; [ "$1" = compat ] && v=OFF && n=nano-compat.dll
cmake -S engine/nano -B target/nano-$1 -G "Visual Studio 17 2022" -A x64 -DASR_SRC="$(cygpath -m "$PWD/$SRC")" -DGGML_NATIVE=OFF -DGGML_SSE42=ON \
  -DGGML_AVX=$v -DGGML_AVX2=$v -DGGML_FMA=$v -DGGML_F16C=$v -DGGML_BMI2=$v > target/nano-$1.log
cmake --build target/nano-$1 --config Release --target nano -j "${JOBS:-5}" >> target/nano-$1.log || { grep -E "error|خطأ" target/nano-$1.log | head; exit 1; }
cp target/nano-$1/Release/nano.dll app/resources/$n
