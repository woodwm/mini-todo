cmake_minimum_required(VERSION 3.20)
project(bearing VERSION "${BEARING_VERSION}" LANGUAGES NONE)

install(PROGRAMS "${CMAKE_CURRENT_SOURCE_DIR}/../target/release/bearing-desktop" DESTINATION bin)
install(PROGRAMS "${CMAKE_CURRENT_SOURCE_DIR}/../target/release/bearing" DESTINATION bin)
install(FILES com.woodwm.horizons.desktop DESTINATION share/applications)

set(CPACK_RPM_EXCLUDE_FROM_AUTO_FILELIST_ADDITION
    /usr/share/applications /usr/share/icons /usr/share/icons/hicolor)
foreach(size IN ITEMS 16 32 48 64 128 256 512)
    set(dir "share/icons/hicolor/${size}x${size}")
    install(FILES "../assets/icons/linux/${size}x${size}.png"
            DESTINATION "${dir}/apps" RENAME com.woodwm.horizons.png)
    list(APPEND CPACK_RPM_EXCLUDE_FROM_AUTO_FILELIST_ADDITION
         "/usr/${dir}" "/usr/${dir}/apps")
endforeach()

set(CPACK_GENERATOR "TGZ;DEB;RPM")
set(CPACK_PACKAGE_CONTACT "woodwm <woodwm@users.noreply.github.com>")
set(CPACK_PACKAGE_DESCRIPTION_SUMMARY "Bearing task and calendar planner")
set(CPACK_PACKAGE_FILE_NAME "bearing-${PROJECT_VERSION}-linux-${CMAKE_SYSTEM_PROCESSOR}")
set(CPACK_PACKAGING_INSTALL_PREFIX "/usr")
set(CPACK_DEBIAN_PACKAGE_SHLIBDEPS ON)
set(CPACK_DEBIAN_PACKAGE_SECTION "utils")
set(CPACK_RPM_PACKAGE_RELOCATABLE OFF)
include(CPack)
