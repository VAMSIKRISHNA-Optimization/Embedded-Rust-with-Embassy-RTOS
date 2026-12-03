/*  SYSTEM ATTRIBUTES --------------------------------------------------------------------------------------------------------------------- */
#![no_std]
#![no_main]

#![allow(non_camel_case_types)]
/*  --------------------------------------------------------------------------------------------------------------------------------------- */

/*  MODULES ------------------------------------------------------------------------------------------------------------------------------- */
mod hw_init;    // Hardware initialization routines (clocks, power, GPIO, SysTick)
mod xspi2;      // XSPI2 peripheral initialization routines (Port N AF9 pins, VDDXSPI2 power isolation)
mod jump_appli; // Jump to Application in external flash (VDDXSPI2 must be enabled first)
/*  --------------------------------------------------------------------------------------------------------------------------------------- */


/*  IMPORTS ------------------------------------------------------------------------------------------------------------------------------- */
    // 1. Core & Panic Handler Imports
    use panic_halt as _;

    // 2. Cortex-M Core Imports
    use cortex_m::asm;
    use cortex_m::peripheral::syst::SystClkSource;
    use cortex_m::peripheral::SYST;
    use cortex_m_rt::entry;

    // 3. STM32H7S3L8 Peripheral Access Crate (PAC) Imports
    use stm32_metapac::{FLASH, GPIOD, PWR, RCC};
        // 3.1 GPIO Register Value Enums
        use stm32_metapac::gpio::vals as gpio_vals;
        // 3.2 PWR Register Value Enums
        use stm32_metapac::pwr::vals as pwr_vals;
        // 3.3 RCC Register Value Enums
        use stm32_metapac::rcc::vals as rcc_vals;
/*  --------------------------------------------------------------------------------------------------------------------------------------- */


/*  CONSTANTS & CLOCK PARAMETERS ---------------------------------------------------------------------------------------------------------- */
    // System Core Frequency after PLL1 Lock (600 MHz)
    const SYSCLK_HZ             : u32 = 600_000_000;

    // SysTick 1 ms reload value (Counter wraps every N + 1 cycles; max 24-bit value is 16_777_215)
    const SYSTICK_RELOAD_1MS    : u32 = (SYSCLK_HZ / 1_000) - 1; // 599_999

    // Nucleo-H7S3L8 User LED Pin Indices on Port D
    const LD1_GREEN_PIN         : usize = 10; // PD10
    const LD2_YELLOW_PIN        : usize = 13; // PD13
/*  --------------------------------------------------------------------------------------------------------------------------------------- */

 
/*  CORTEX-M ENTRY POINT ------------------------------------------------------------------------------------------------------------------ */
#[entry]
fn main() -> !
{
    // 0. Take ownership of Cortex-M7 core peripherals (SCB, SYST, etc.)
    let mut cp = cortex_m::Peripherals::take().unwrap();

    // Optional 1-second startup escape hatch on default 64 MHz HSI
    asm::delay(64_000_000);

    // 1. Enable Cortex-M7 Instruction Cache (invalidates cache + executes DSB/ISB internally)
    cp.SCB.enable_icache();

    // 2. Initialize Internal LDO Power & VOS High Core Voltage
    init_power_and_vos0();

    // 3. Lock 24 MHz HSE + PLL1 to 600 MHz
    init_clocks_600mhz();

    // 4. Configure SysTick for exact 1 ms hardware ticks (must run AFTER 600 MHz clock switch)
    init_systick(&mut cp.SYST);

    // 5. Initialize On-Board User LEDs (PD10 & PD13)
    init_leds();

    // 6. Blink Loop (Exact 500 ms alternating LD1 Green and LD2 Yellow)
    loop
    {
        // LD1 ON, LD2 OFF
        GPIOD.bsrr().write(|w|
        {
            w.set_bs(LD1_GREEN_PIN, true);
            w.set_br(LD2_YELLOW_PIN, true);
        });
        delay_ms(&mut cp.SYST, 500);

        // LD1 OFF, LD2 ON
        GPIOD.bsrr().write(|w|
        {
            w.set_br(LD1_GREEN_PIN, true);
            w.set_bs(LD2_YELLOW_PIN, true);
        });
        delay_ms(&mut cp.SYST, 500);
    }
}
/*  --------------------------------------------------------------------------------------------------------------------------------------- */



