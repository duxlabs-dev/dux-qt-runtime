find_package(PkgConfig REQUIRED)
pkg_check_modules(xkbcommon REQUIRED IMPORTED_TARGET xkbcommon)

qt_add_library(quickshell-xkb STATIC
	xkb.cpp
)

qt_add_qml_module(quickshell-xkb
	URI Quickshell.Xkb
	VERSION 1.0
	DEPENDENCIES QtQml
)

target_link_libraries(quickshell-xkb PRIVATE Qt::Qml PkgConfig::xkbcommon)

target_link_libraries(quickshell PRIVATE quickshell-xkbplugin)

if (BUILD_TESTING)
	add_subdirectory(test)
endif()
