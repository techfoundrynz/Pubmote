#![no_std]
#![no_main]
extern crate alloc;
use alloc::{boxed::Box, rc::Rc};
use esp_hal::{clock::CpuClock, main, system::{Cpu, Stack}, timer::timg::TimerGroup};
use slint::platform::{Platform, WindowAdapter, software_renderer::*};
slint::include_modules!();
esp_bootloader_esp_idf::esp_app_desc!();

struct P(Rc<MinimalSoftwareWindow>);
impl Platform for P {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
    fn duration_since_start(&self) -> core::time::Duration {
        core::time::Duration::from_micros(esp_hal::time::Instant::now().duration_since_epoch().as_micros())
    }
}
#[panic_handler]
fn panic(i: &core::panic::PanicInfo) -> ! {
    esp_println::println!("{i}");
    loop {}
}
static mut CORE1: Stack<4096> = Stack::new();

#[main]
fn main() -> ! {
    let p = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    esp_alloc::heap_allocator!(size: 100 * 1024);
    let psram = esp_hal::psram::Psram::new(p.PSRAM, Default::default());
    let (start, size) = psram.raw_parts();
    unsafe { esp_alloc::HEAP.add_region(esp_alloc::HeapRegion::new(start, size, esp_alloc::MemoryCapability::External.into())) };
    let timg0 = TimerGroup::new(p.TIMG0);
    esp_rtos::start(timg0.timer0);
    #[allow(static_mut_refs)]
    esp_rtos::start_second_core(p.CPU_CTRL, unsafe { &mut CORE1 }, || {});
    esp_rtos::thread::ThreadSpawner::new(32 * 1024).with_name("ui").with_priority(20).with_pinned_to(Cpu::AppCpu).spawn(ui).detach();
    let wifi = esp_radio::wifi::WifiController::new(p.WIFI, Default::default()).unwrap();
    let mut now = wifi.esp_now();
    let _ = now.send(&[1; 6], &[0; 17]);
    let ble = esp_radio::ble::controller::BleConnector::new(p.BT, Default::default()).unwrap();
    core::mem::forget(ble);
    loop {
        esp_rtos::CurrentThreadHandle::get().delay(esp_hal::time::Duration::from_millis(10));
    }
}
fn ui() {
    let w = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
    slint::platform::set_platform(Box::new(P(w.clone()))).unwrap();
    let ui = AppWindow::new().unwrap();
    w.set_size(slint::PhysicalSize::new(466, 466));
    ui.show().unwrap();
    slint::platform::update_timers_and_animations();
    w.draw_if_needed(|r| {
        struct L;
        impl LineBufferProvider for &mut L {
            type TargetPixel = Rgb565Pixel;
            fn process_line(&mut self, _l: usize, range: core::ops::Range<usize>, f: impl FnOnce(&mut [Rgb565Pixel])) {
                let mut b = alloc::vec![Rgb565Pixel(0); range.len()];
                f(&mut b);
                core::hint::black_box(&b);
            }
        }
        r.render_by_line(&mut L);
    });
}
