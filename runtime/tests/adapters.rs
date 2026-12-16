#![cfg(all(target_os = "linux", target_arch = "aarch64"))]

use viz_gpu::Runtime;

#[test]
#[ignore = "run with fresh process driver selection on an ARM64 Linux GPU host"]
fn selects_expected_adapter() {
    let runtime = pollster::block_on(Runtime::new()).unwrap();
    let adapter = &runtime.adapter;
    let backend = format!("{:?}", adapter.backend);
    let device_type = format!("{:?}", adapter.device_type);
    eprintln!("selected {} / {backend} / {device_type}", adapter.name);
    if let Ok(expected) = std::env::var("VIZ_TEST_ADAPTER_BACKEND") {
        assert_eq!(backend, expected);
    }
    if let Ok(expected) = std::env::var("VIZ_TEST_ADAPTER_NAME") {
        assert!(adapter.name.contains(&expected), "{adapter:?}");
    }
    runtime.queue.submit([]);
    runtime
        .device
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
}
