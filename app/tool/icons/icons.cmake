get_filename_component(ICON_TOOL "${CMAKE_CURRENT_LIST_DIR}" ABSOLUTE)
set(ICON_OUTPUT "${CMAKE_BINARY_DIR}/dimensions-icons")
file(GLOB ICON_BLOCKS CONFIGURE_DEPENDS "${ICON_TOOL}/blocks/*.png")
if(WIN32)
  set(ICON_PLATFORM windows)
else()
  set(ICON_PLATFORM linux)
endif()
add_custom_command(
  OUTPUT "${ICON_OUTPUT}/complete"
  COMMAND cargo run --locked --manifest-path "${ICON_TOOL}/Cargo.toml"
          --target-dir "${ICON_OUTPUT}/target" -- ${ICON_PLATFORM} "${ICON_OUTPUT}"
  COMMAND ${CMAKE_COMMAND} -E touch "${ICON_OUTPUT}/complete"
  DEPENDS "${ICON_TOOL}/Cargo.toml" "${ICON_TOOL}/Cargo.lock" "${ICON_TOOL}/src/main.rs"
          "${ICON_TOOL}/Dimensions.svg" ${ICON_BLOCKS}
  VERBATIM
)
add_custom_target(dimensions_icons DEPENDS "${ICON_OUTPUT}/complete")
add_dependencies(${BINARY_NAME} dimensions_icons)
install(DIRECTORY "${ICON_OUTPUT}/icons" DESTINATION "${INSTALL_BUNDLE_DATA_DIR}" COMPONENT Runtime)
if(WIN32)
  target_include_directories(${BINARY_NAME} PRIVATE "${ICON_OUTPUT}/icons")
else()
  install(DIRECTORY "${ICON_OUTPUT}/hicolor" DESTINATION "${CMAKE_INSTALL_PREFIX}/share/icons" COMPONENT Runtime)
endif()
