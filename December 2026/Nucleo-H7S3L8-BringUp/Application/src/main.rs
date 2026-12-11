#![no_std]
#![no_main]

use panic_halt as _;

use embassy_executor::Spawner;
use embassy_stm32::gpio::{Level, Output, Speed};
use embassy_stm32::mode::Blocking;
// use embassy_stm32::rcc::{self, SupplyConfig};
use embassy_stm32::usart::{Config as UartConfig, UartTx};
use embassy_stm32::Config;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use embassy_time::Timer;
use embassy_stm32::time::Hertz;
use core::fmt::Write;

// Signals to hand off execution: Green -> Yellow -> Red -> Green
static SIG_GREEN: Signal<CriticalSectionRawMutex, ()>   = Signal::new();
static SIG_YELLOW: Signal<CriticalSectionRawMutex, ()>  = Signal::new();
static SIG_RED: Signal<CriticalSectionRawMutex, ()>     = Signal::new();

// Multi-producer channel feeding the UART logger task
static LOG_CH: Channel<CriticalSectionRawMutex, &'static str, 8> = Channel::new();

#[embassy_executor::task]
async fn green_led_task(mut led: Output<'static>) 
{
    loop 
    {
        SIG_GREEN.wait().await;
        led.set_high();
        LOG_CH.send("Task 1: LD1 Green ON (PD10)\r\n").await;
        Timer::after_millis(400).await;
        led.set_low();
        SIG_YELLOW.signal(());
    }
}

#[embassy_executor::task]
async fn yellow_led_task(mut led: Output<'static>) 
{
    loop 
    {
        SIG_YELLOW.wait().await;
        led.set_high();
        LOG_CH.send("Task 2: LD2 Yellow ON (PD13)\r\n").await;
        Timer::after_millis(400).await;
        led.set_low();
        SIG_RED.signal(());
    }
}

#[embassy_executor::task]
async fn red_led_task(mut led: Output<'static>) 
{
    loop 
    {
        SIG_RED.wait().await;
        led.set_high();
        LOG_CH.send("Task 3: LD3 Red ON (PB7)\r\n").await;
        Timer::after_millis(400).await;
        led.set_low();
        SIG_GREEN.signal(());
    }
}


struct StackBuf 
{
    buf: [u8; 96],
    len: usize,
}

impl StackBuf 
{
    fn new() -> Self 
    {
        Self { buf: [0; 96], len: 0 }
    }
    fn as_bytes(&self) -> &[u8] 
    {
        &self.buf[..self.len]
    }
}

impl core::fmt::Write for StackBuf 
{
    fn write_str(&mut self, s: &str) -> core::fmt::Result 
    {
        let bytes = s.as_bytes();
        let avail = self.buf.len().saturating_sub(self.len);
        let n = bytes.len().min(avail);
        self.buf[self.len..self.len + n].copy_from_slice(&bytes[..n]);
        self.len += n;
        Ok(())
    }
}

#[embassy_executor::task]
async fn uart_logger_task(mut tx: UartTx<'static, Blocking>) 
{
    // Enable Cortex-M7 DWT cycle counter (unlock LAR first so it works without a debugger)
    let mut cp = unsafe { cortex_m::Peripherals::steal() };
    cp.DCB.enable_trace();
    unsafe { core::ptr::write_volatile(0xE000_1FB0 as *mut u32, 0xC5AC_CE55) };
    cp.DWT.enable_cycle_counter();

    let start = cortex_m::peripheral::DWT::cycle_count();
    Timer::after_millis(100).await;
    let cycles = cortex_m::peripheral::DWT::cycle_count().wrapping_sub(start);
    let mhz = cycles / 100_000; // cycles per 100 ms -> MHz

    let sws = embassy_stm32::pac::RCC.cfgr().read().sws().to_bits();

    let mut line = StackBuf::new();
    let _ = write!
    (
        line,
        "\r\n=== Embassy XIP Running | SWS={} | Measured CPU: {} MHz ({} cycles / 100ms) ===\r\n",
        sws, mhz, cycles
    );
    let _ = tx.blocking_write(line.as_bytes());
    loop 
    {
        let msg = LOG_CH.receive().await;
        let _   = tx.blocking_write(msg.as_bytes());
    }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) 
{
    // Match bootloader LDO supply config so PWR init does not stall
    let mut config = Config::default();
    {
        use embassy_stm32::rcc::*;

        config.rcc.supply_config = SupplyConfig::LDO;
        config.rcc.voltage_scale = VoltageScale::HIGH;

        // Keep 64 MHz HSI enabled so Embassy can safely park SYSCLK while locking PLL1
        config.rcc.hsi = Some(HSIPrescaler::DIV1);

        // NUCLEO-H7S3L8 24 MHz HSE crystal (use HseMode::Bypass if Boot sets HSEBYP)
        config.rcc.hse = Some(Hse 
        {
            freq: Hertz(24_000_000),
            mode: HseMode::Oscillator,
        });

        // 24 MHz / 2 = 12 MHz -> 12 MHz * 50 = 600 MHz VCO -> / 1 = 600 MHz SYSCLK
        config.rcc.pll1 = Some(Pll 
        {
            source: PllSource::HSE,
            prediv: PllPreDiv::DIV2,
            mul: PllMul::MUL50,
            divp: Some(PllDiv::DIV1), // 600 MHz -> SYSCLK
            divq: Some(PllDiv::DIV3), // 200 MHz -> optional kernel clock
            divr: None,
            divs: None,
            divt: None,
        });

        config.rcc.sys      = Sysclk::PLL1_P;     // 600 MHz CPU / SYSCLK
        config.rcc.ahb_pre  = AHBPrescaler::DIV2; // 300 MHz HCLK (keeps XSPI2 at 75 MHz)
        config.rcc.apb1_pre = APBPrescaler::DIV2; // 150 MHz (USART3, TIM2..TIM7)
        config.rcc.apb2_pre = APBPrescaler::DIV2; // 150 MHz
        config.rcc.apb4_pre = APBPrescaler::DIV2; // 150 MHz
        config.rcc.apb5_pre = APBPrescaler::DIV2; // 150 MHz
    }

    let p = embassy_stm32::init(config);

    // NUCLEO-H7S3L8 User LEDs: LD1 = PD10, LD2 = PD13, LD3 = PB7
    let ld1_green   = Output::new(p.PD10, Level::Low, Speed::Low);
    let ld2_yellow  = Output::new(p.PD13, Level::Low, Speed::Low);
    let ld3_red     = Output::new(p.PB7, Level::Low, Speed::Low);

    // ST-LINK VCP: USART3 TX on PD8 at 115200 8N1 (blocking to avoid D-Cache DMA issues)
    let mut uart_cfg    = UartConfig::default();
    uart_cfg.baudrate           = 115_200;
    let uart_tx = UartTx::new_blocking(p.USART3, p.PD8, uart_cfg).unwrap();

    // Spawn all 4 tasks
    spawner.spawn(uart_logger_task(uart_tx).unwrap());
    spawner.spawn(green_led_task(ld1_green).unwrap());
    spawner.spawn(yellow_led_task(ld2_yellow).unwrap());
    spawner.spawn(red_led_task(ld3_red).unwrap());

    // Kick off the sequential blink cycle
    SIG_GREEN.signal(());
}