cmake_minimum_required(VERSION 3.21)
project(mufarregh_nano C CXX)
set(CMAKE_MSVC_RUNTIME_LIBRARY MultiThreaded) # بلا اعتماد على مكتبات Visual C++
foreach(o TESTS EXAMPLES TOOLS SHARED)
  set(TRANSCRIBE_BUILD_${o} OFF CACHE BOOL "" FORCE)
endforeach()
include_directories(${ASR_SRC}/include ${ASR_SRC}/src ${ASR_SRC}) # المصدر يفترض أنه المشروع الأعلى
add_subdirectory(${ASR_SRC} asr EXCLUDE_FROM_ALL)
add_library(nano SHARED nano.cpp)
target_compile_options(nano PRIVATE /utf-8)
target_link_libraries(nano PRIVATE transcribe)
