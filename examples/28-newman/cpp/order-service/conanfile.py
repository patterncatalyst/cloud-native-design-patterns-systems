"""examples/28-newman/cpp: Conan 2 recipe (shared with example 01 so the Conan cache and lock are reused).

Drogon REST service with libpq (the direct C client). The recipe and conan.lock are
copied from example 01, so they also list spdlog and OpenTelemetry C++, which this
service does not link: keeping them makes the lock byte-identical, so CI reuses example
01's Conan cache entry instead of adding one. Exact pins; ConanCenter is the only remote.
"""

from conan import ConanFile


class CloudNative01Conan(ConanFile):
    settings = "os", "compiler", "build_type", "arch"
    generators = "CMakeDeps", "CMakeToolchain"

    default_options = {
        # Static linkage everywhere for a portable runtime image.
        "*/*:shared": False,
        # Drogon only needs Boost for pre-C++17 toolchains.
        "drogon/*:with_boost": False,
    }

    def requirements(self):
        self.requires("drogon/1.9.13")
        self.requires("libpq/17.11")
        self.requires("spdlog/1.17.0")
        self.requires("opentelemetry-cpp/1.26.0")
        # opentelemetry-cpp pins nlohmann_json 3.11.3; take the newest release.
        self.requires("nlohmann_json/3.12.0", override=True)
        self.requires("jsoncpp/1.9.8", override=True)  # drogon pins jsoncpp 1.9.5
        self.requires("util-linux-libuuid/2.41.2", override=True)  # drogon pins util-linux-libuuid 2.39.2
        self.requires("fmt/12.2.0", override=True)  # spdlog pins fmt 12.1.0
        self.requires("lz4/1.10.0", override=True)  # librdkafka and libpq pin lz4 1.9.4
