use core::fmt::{self, Write};
use stm32_metapac::{GPIOD, RCC, USART3};
use stm32_metapac::gpio::vals as gpio_vals;

// Update this to match your APB1 (PCLK1) clock frequency in hw_init.rs
const PCLK1_HZ: u32 = 150_000_000;
const BAUD_RATE: u32 = 115_200;

pub struct Uart3;

pub fn init_uart3()
{
    // 1. Enable GPIOD (AHB4) and USART3 (APB1L) peripheral clocks
    RCC.ahb4enr().modify(|w| w.set_gpioden(true));
    RCC.apb1enr1().modify(|w| w.set_usart3en(true));
    let _ = RCC.apb1enr1().read();

    // 2. Configure PD8 (USART3_TX) as Alternate Function 7, Push-Pull, Very High Speed
    GPIOD.moder().modify(|w| w.set_moder(8, gpio_vals::Moder::ALTERNATE));
    GPIOD.otyper().modify(|w| w.set_ot(8, gpio_vals::Ot::PUSH_PULL));
    GPIOD.ospeedr().modify(|w| w.set_ospeedr(8, gpio_vals::Ospeedr::VERY_HIGH_SPEED));
    GPIOD.afr(1).modify(|w| w.set_afr(0, 7)); // PD8 is pin 0 of AFRH (afr(1))

    // 3. Disable USART3, set baud rate (oversampling by 16), then enable TX + USART3
    USART3.cr1().write(|w| w.0 = 0);
    USART3.brr().write(|w| w.0 = (PCLK1_HZ + (BAUD_RATE / 2)) / BAUD_RATE);
    USART3.cr1().modify(|w|
    {
        w.set_te(true);
        w.set_ue(true);
    });
}

pub fn write_byte(b: u8)
{
    while !USART3.isr().read().txe() {}
    USART3.tdr().write(|w| w.0 = b as u32);
}

pub fn flush()
{
    while !USART3.isr().read().tc() {}
}


impl Write for Uart3
{
    fn write_str(&mut self, s: &str) -> fmt::Result
    {
        for b in s.bytes()
        {
            if b == b'\n'
            {
                write_byte(b'\r');
            }
            write_byte(b);
        }
        Ok(())
    }
}