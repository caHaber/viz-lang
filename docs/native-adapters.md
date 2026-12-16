# Native adapter selection on ARM64 Linux

The native runtime tries hardware Vulkan, hardware GL, software Vulkan, then
software GL. It moves to the next candidate if device creation fails with the
runtime's required limits. Other targets keep wgpu's default adapter selection.
`Runtime::adapter` reports the adapter that actually opened. Path-specific
requirements, such as support for indirect execution, are checked by the
workload.

The Vulkan instance stays alive for the process to avoid the concurrent
create/drop loader race seen with Vulkan loader 1.4.309. Each runtime still
opens its own device and queue. The GL instance is created per call when
needed because EGL makes its context current on a thread.

Software classification uses the device type and known software renderer
names. An adapter reported as `Other` remains eligible for hardware
preference. wgpu's GL implementation uses that device type for some renderers
it cannot classify.

## Reproduce on Raspberry Pi 5

Run each case in a fresh process so the Vulkan loader observes the test's
`VK_DRIVER_FILES`. The probe opens a device, reports its backend and renderer,
and completes an empty queue submission. These are adapter checks.

```sh
source target/env.sh
export CARGO_BUILD_JOBS=1 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
lvp=/usr/share/vulkan/icd.d/lvp_icd.json
v3d=/usr/share/vulkan/icd.d/broadcom_icd.json

VK_DRIVER_FILES="$lvp:$v3d" VIZ_TEST_ADAPTER_BACKEND=Vulkan VIZ_TEST_ADAPTER_NAME=V3D \
  cargo test -p viz-gpu --test adapters -- --ignored --nocapture
VK_DRIVER_FILES="$lvp" VIZ_TEST_ADAPTER_BACKEND=Gl VIZ_TEST_ADAPTER_NAME=V3D \
  cargo test -p viz-gpu --test adapters -- --ignored --nocapture
VK_DRIVER_FILES="$lvp" LIBGL_ALWAYS_SOFTWARE=true \
  VIZ_TEST_ADAPTER_BACKEND=Vulkan VIZ_TEST_ADAPTER_NAME=llvmpipe \
  cargo test -p viz-gpu --test adapters -- --ignored --nocapture
```

The three cases selected V3D 7.1.10.2 (Vulkan), V3D 7.1.10.2 (GL), and
llvmpipe (Vulkan) respectively on a Pi 5. An additional process with no
usable Vulkan ICD selected V3D 7.1.10.2 (GL). GL workload coverage depends
on the backend capabilities reported by the opened adapter.
