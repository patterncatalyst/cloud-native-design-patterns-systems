cmake_minimum_required(VERSION 3.31)
project(ws-server CXX)

set(CMAKE_CXX_STANDARD 23)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

add_compile_options(-Wall -Wextra)
# gcc-toolset-15's libstdc++ is newer than the one in ubi-minimal: link it statically.
add_link_options(-static-libstdc++ -static-libgcc)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

set(CMAKE_CXX_LINK_EXECUTABLE
    "<CMAKE_CXX_COMPILER> <FLAGS> <CMAKE_CXX_LINK_FLAGS> <LINK_FLAGS> \
     <OBJECTS> -o <TARGET> -Wl,--start-group <LINK_LIBRARIES> -Wl,--end-group")

find_package(Drogon CONFIG REQUIRED)
find_package(redis++ CONFIG REQUIRED)  # redis-plus-plus (sw/redis++) from Conan; brings hiredis
find_package(protobuf CONFIG REQUIRED)
find_package(Threads REQUIRED)

# The wire contract is shared with the Rust edition: one proto directory at the example root.
set(PROTO_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../../proto" CACHE PATH "directory holding envelope.proto and backplane.proto")
set(PROTO_GEN_DIR "${CMAKE_CURRENT_BINARY_DIR}/gen")

# Wire types and the hub logic that does not depend on Drogon.
add_library(ws-wire STATIC src/session_hub.cpp)
target_include_directories(ws-wire PUBLIC src "${PROTO_GEN_DIR}")
target_link_libraries(ws-wire PUBLIC protobuf::libprotobuf)
protobuf_generate(
    TARGET ws-wire
    LANGUAGE cpp
    PROTOS "${PROTO_DIR}/envelope.proto" "${PROTO_DIR}/backplane.proto"
    IMPORT_DIRS "${PROTO_DIR}"
    PROTOC_OUT_DIR "${PROTO_GEN_DIR}")

add_executable(ws-server src/main.cpp)
target_link_libraries(ws-server PRIVATE
    ws-wire Drogon::Drogon redis++::redis++_static Threads::Threads)

# Unit tests for the session hub: window, replay, resume and TTL (run by ctest in the image build).
enable_testing()
add_executable(session_hub_test tests/session_hub_test.cpp)
target_link_libraries(session_hub_test PRIVATE ws-wire)
add_test(NAME session_hub COMMAND session_hub_test)
