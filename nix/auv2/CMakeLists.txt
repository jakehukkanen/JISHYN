cmake_minimum_required(VERSION 3.21)

project(jishyn_auv2 LANGUAGES C CXX OBJC OBJCXX)

if(NOT APPLE)
  message(FATAL_ERROR "JISHYN AUv2 wrappers can only be built on macOS.")
endif()

if(NOT DEFINED CMAKE_OSX_DEPLOYMENT_TARGET)
  set(CMAKE_OSX_DEPLOYMENT_TARGET "10.13" CACHE STRING "Minimum macOS version")
endif()

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

set(CLAP_WRAPPER_DIR "" CACHE PATH "Path to free-audio/clap-wrapper source")
set(CLAP_SDK_ROOT "" CACHE PATH "Path to free-audio/clap SDK source")
set(AUDIOUNIT_SDK_ROOT "" CACHE PATH "Path to apple/AudioUnitSDK source")
set(JISHYN_CLAP_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../../target/bundled" CACHE PATH "Directory containing bundled .clap plugins")
set(JISHYN_BUNDLE_VERSION "0.4.1" CACHE STRING "AUv2 bundle version")

if(NOT EXISTS "${CLAP_WRAPPER_DIR}/CMakeLists.txt")
  message(FATAL_ERROR "CLAP_WRAPPER_DIR must point to free-audio/clap-wrapper (got: '${CLAP_WRAPPER_DIR}')")
endif()

set(CLAP_WRAPPER_DOWNLOAD_DEPENDENCIES OFF CACHE BOOL "Disable network downloads in Nix/CI" FORCE)
set(CLAP_WRAPPER_BUILD_AUV2 ON CACHE BOOL "Enable AUv2 support" FORCE)
set(CLAP_WRAPPER_BUILD_TESTS OFF CACHE BOOL "Disable clap-wrapper tests" FORCE)
set(CLAP_WRAPPER_COPY_AFTER_BUILD OFF CACHE BOOL "Do not auto-copy into ~/Library" FORCE)

add_subdirectory("${CLAP_WRAPPER_DIR}" clap-wrapper EXCLUDE_FROM_ALL)

function(jishyn_add_auv2 target_id output_name bundle_id instrument_type subtype_code clap_pkg)
  set(_clap_path "${JISHYN_CLAP_DIR}/${clap_pkg}.clap")
  if(NOT EXISTS "${_clap_path}")
    set(_clap_path_alt "${JISHYN_CLAP_DIR}/${output_name}.clap")
    if(EXISTS "${_clap_path_alt}")
      set(_clap_path "${_clap_path_alt}")
    else()
      message(FATAL_ERROR "Missing CLAP bundle for ${clap_pkg}: checked '${_clap_path}' and '${_clap_path_alt}'")
    endif()
  endif()

  add_library("${target_id}_auv2" MODULE)
  target_add_auv2_wrapper(
    TARGET "${target_id}_auv2"
    OUTPUT_NAME "${output_name}"
    BUNDLE_IDENTIFIER "${bundle_id}"
    BUNDLE_VERSION "${JISHYN_BUNDLE_VERSION}"
    MANUFACTURER_NAME "Jake Hukkanen"
    MANUFACTURER_CODE "JSHN"
    INSTRUMENT_TYPE "${instrument_type}"
    SUBTYPE_CODE "${subtype_code}"
    MACOS_EMBEDDED_CLAP_LOCATION "${_clap_path}"
  )
endfunction()

# Main synthesizer (Music Device)
jishyn_add_auv2(jishyn        "JISHYN"       "com.jakehukkanen.jishyn.au"       "aumu" "jshn" "jishyn")

# Standalone FX units (Audio Effect)
jishyn_add_auv2(j_chorus      "J-Chorus"     "com.jakehukkanen.j-chorus.au"     "aufx" "jchr" "j-chorus")
jishyn_add_auv2(j_clipper     "J-Clipper"    "com.jakehukkanen.j-clipper.au"    "aufx" "jclp" "j-clipper")
jishyn_add_auv2(j_delay       "J-Delay"      "com.jakehukkanen.j-delay.au"      "aufx" "jdly" "j-delay")
jishyn_add_auv2(j_dispersion  "J-Dispersion" "com.jakehukkanen.j-dispersion.au" "aufx" "jdsp" "j-dispersion")
jishyn_add_auv2(j_dist        "J-Dist"       "com.jakehukkanen.j-dist.au"       "aufx" "jdst" "j-dist")
jishyn_add_auv2(j_filter      "J-Filter"     "com.jakehukkanen.j-filter.au"     "aufx" "jflt" "j-filter")
jishyn_add_auv2(j_flanger     "J-Flanger"    "com.jakehukkanen.j-flanger.au"    "aufx" "jflg" "j-flanger")
jishyn_add_auv2(j_freqshift   "J-FreqShift"  "com.jakehukkanen.j-freqshift.au"  "aufx" "jfrq" "j-freqshift")
jishyn_add_auv2(j_limiter     "J-Limiter"    "com.jakehukkanen.j-limiter.au"    "aufx" "jlmt" "j-limiter")
jishyn_add_auv2(j_mbdist      "J-MBDist"     "com.jakehukkanen.j-mbdist.au"     "aufx" "jmbd" "j-mbdist")
jishyn_add_auv2(j_ott         "J-OTT"        "com.jakehukkanen.j-ott.au"        "aufx" "jott" "j-ott")
jishyn_add_auv2(j_phaser      "J-Phaser"     "com.jakehukkanen.j-phaser.au"     "aufx" "jphs" "j-phaser")
jishyn_add_auv2(j_reverb      "J-Reverb"     "com.jakehukkanen.j-reverb.au"     "aufx" "jrvb" "j-reverb")
jishyn_add_auv2(j_tuberes     "J-TubeRes"    "com.jakehukkanen.j-tuberes.au"    "aufx" "jtbr" "j-tuberes")
jishyn_add_auv2(j_utility     "J-Utility"    "com.jakehukkanen.j-utility.au"    "aufx" "jutl" "j-utility")
