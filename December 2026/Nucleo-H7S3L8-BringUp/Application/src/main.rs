#![no_std]
#![no_main]

use panic_halt as _;

use embassy_executor::Spawner;
use embassy_stm32::gpio::{Level, Output, Speed};
use embassy_stm32::mode::Blocking;
use embassy_stm32::rcc::{self, SupplyConfig};
use embassy_stm32::usart::{Config as UartConfig, UartTx};
use embassy_stm32::Config;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use embassy_time::Timer;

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

#[embassy_executor::task]
async fn uart_logger_task(mut tx: UartTx<'static, Blocking>) 
{
    let _ = tx.blocking_write(b"\r\n=== Embassy Application Running at 0x7000_0000 ===\r\n");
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
    let mut config           = Config::default();
    config.rcc.supply_config = SupplyConfig::LDO;
    config.rcc.voltage_scale = rcc::VoltageScale::HIGH;

    let p = embassy_stm32::init(config);

    // NUCLEO-H7S3L8 User LEDs: LD1 = PD10, LD2 = PD13, LD3 = PB7
    let ld1_green   = Output::new(p.PD10, Level::Low, Speed::Low);
    let ld2_yellow  = Output::new(p.PD13, Level::Low, Speed::Low);
    let ld3_red     = Output::new(p.PB7, Level::Low, Speed::Low);

    // ST-LINK VCP: USART3 TX on PD8 at 115200 8N1 (blocking to avoid D-Cache DMA issues)
    let mut uart_cfg    = UartConfig::default();
    uart_cfg.baudrate   = 115_200;
    let uart_tx         = UartTx::new_blocking(p.USART3, p.PD8, uart_cfg).unwrap();

    // Spawn all 4 tasks
    spawner.spawn(uart_logger_task(uart_tx).unwrap());
    spawner.spawn(green_led_task(ld1_green).unwrap());
    spawner.spawn(yellow_led_task(ld2_yellow).unwrap());
    spawner.spawn(red_led_task(ld3_red).unwrap());

    // Kick off the sequential blink cycle
    SIG_GREEN.signal(());
}