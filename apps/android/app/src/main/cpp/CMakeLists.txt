cmake_minimum_required(VERSION 3.22.1)
project(campus_outline LANGUAGES CXX)

find_package(MapLibreAndroid REQUIRED CONFIG)
# The SDK's Prefab exports the host interface. Its Vulkan C++ types come
# from the Vulkan-Headers revision used to build MapLibre Android 13.7.1.
include(FetchContent)
FetchContent_Declare(vulkan_headers
    URL https://codeload.github.com/KhronosGroup/Vulkan-Headers/tar.gz/015e25c3c91b70eb1a754d36fb14c4ba6ad9b0b9
    URL_HASH SHA256=666700236101d288dea8bb080c6f8039467cb1d29ea1e1aae6f93a819f4f9029)
FetchContent_MakeAvailable(vulkan_headers)

find_program(GLSLC glslc PATHS "${ANDROID_NDK}/shader-tools/${ANDROID_HOST_TAG}"
    NO_DEFAULT_PATH NO_CMAKE_FIND_ROOT_PATH REQUIRED)
foreach(stage vert frag)
    set(header "${CMAKE_CURRENT_BINARY_DIR}/outline.${stage}.inc")
    add_custom_command(OUTPUT "${header}"
        COMMAND "${GLSLC}" -c -mfmt=c -o "${header}" "${CMAKE_CURRENT_SOURCE_DIR}/outline.${stage}"
        DEPENDS "outline.${stage}" VERBATIM)
    list(APPEND shaders "${header}")
endforeach()
add_library(campus_outline SHARED outline.cpp ${shaders})
target_compile_features(campus_outline PRIVATE cxx_std_20)
target_include_directories(campus_outline PRIVATE "${CMAKE_CURRENT_BINARY_DIR}")
target_link_libraries(campus_outline PRIVATE MapLibreAndroid::maplibre Vulkan::Headers vulkan log)
