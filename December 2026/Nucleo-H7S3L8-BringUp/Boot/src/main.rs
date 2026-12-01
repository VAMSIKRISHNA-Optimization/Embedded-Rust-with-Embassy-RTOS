/*  SYSTEM ATTRIBUTES --------------------------------------------------------------------------------------------------------------------- */
#![no_std]
#![no_main]

#![allow(non_camel_case_types)]
/*  --------------------------------------------------------------------------------------------------------------------------------------- */


/*  IMPORTS ------------------------------------------------------------------------------------------------------------------------------- */
    // 1. Core & Panic Handler Imports
    use panic_halt as _;

    // 2. Cortex-M Core Imports
    use cortex_m::asm;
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

    // Approximate loop cycles for 500 ms delay at 600 MHz
    const HALF_SECOND_CYCLES    : u32 = SYSCLK_HZ / 2;

    // Nucleo-H7S3L8 User LED Pin Indices on Port D
    const LD1_GREEN_PIN         : usize = 10; // PD10
    const LD2_YELLOW_PIN        : usize = 13; // PD13
/*  --------------------------------------------------------------------------------------------------------------------------------------- */




/*  CORTEX-M ENTRY POINT ------------------------------------------------------------------------------------------------------------------ */
#[entry]
fn main() -> !
{
    // 1. Initialize Direct SMPS Power & VOS0 Core Voltage
    init_power_and_vos0();

    // 2. Lock 24 MHz HSE + PLL1 to 600 MHz
    init_clocks_600mhz();

    // 3. Initialize On-Board User LEDs (PD10 & PD13)
    init_leds();

    // 4. Blink Loop (Alternating LD1 Green and LD2 Yellow at 600 MHz)
    loop
    {
        // LD1 ON, LD2 OFF
        GPIOD.bsrr().write(|w|
        {
            w.set_bs(LD1_GREEN_PIN, true);
            w.set_br(LD2_YELLOW_PIN, true);
        });
        asm::delay(HALF_SECOND_CYCLES);

        // LD1 OFF, LD2 ON
        GPIOD.bsrr().write(|w|
        {
            w.set_br(LD1_GREEN_PIN, true);
            w.set_bs(LD2_YELLOW_PIN, true);
        });
        asm::delay(HALF_SECOND_CYCLES);
    }
}
/*  --------------------------------------------------------------------------------------------------------------------------------------- */


/*  HARDWARE INITIALIZATION FUNCTIONS ----------------------------------------------------------------------------------------------------- */
    // 1. Configure Power Supply (Direct SMPS) & Voltage Scaling (VOS0 for 600 MHz)
    fn init_power_and_vos0()
    {
        // 1.1 Select Direct SMPS mode (SDEN = 1, LDOEN = 0, BYPASS = 0)
        // Note: PWR_CSR2 supply bits are write-once until Power-On Reset (POR)
        PWR.csr2().modify(|w|
        {
            w.set_sden(true);
            w.set_ldoen(false);
            w.set_bypass(false);
        });

        // 1.2 Wait until the active voltage scaling level stabilizes
        while !PWR.csr2().read().actvosrdy() {}

        // 1.3 Step up core voltage to VOS0 (required for SYSCLK > 400 MHz up to 600 MHz)
        PWR.csr4().modify(|w|
        {
            w.set_vos(pwr_vals::Vos::VOS_HIGH);
        });

        // 1.4 Wait until VOS0 regulator output is ready
        while !PWR.csr4().read().vosrdy() {}
    }

    // 2. Configure 24 MHz HSE + PLL1 for 600 MHz SYSCLK and 300 MHz AHB
    fn init_clocks_600mhz()
    {
        // 2.1 Enable external 24 MHz HSE crystal oscillator (X2 on Nucleo-H7S3L8)
        RCC.cr().modify(|w|
        {
            w.set_hseon(true);
        });
        while !RCC.cr().read().hserdy() {}

        // 2.2 Increase Flash read latency to 7 wait states before raising frequency to 300 MHz HCLK
        FLASH.acr().modify(|w|
        {
            w.set_latency(7);
            w.set_wrhighfreq(3);
        });
        while FLASH.acr().read().latency() != 7 {}

        // 2.3 Configure PLL1 Source (24 MHz HSE) and Pre-divider (DIVM1 = 6 -> 4 MHz VCO input)
        RCC.pllckselr().modify(|w|
        {
            w.set_pllsrc(rcc_vals::Pllsrc::HSE);
            w.set_divm1(6);
        });

        // 2.4 Configure PLL1 VCO range (Wide VCO, 4-8 MHz input) and enable P & Q outputs
        RCC.pllcfgr().modify(|w|
        {
            w.set_pll1rge(rcc_vals::Pllrge::RANGE4);
            w.set_pll1vcosel(rcc_vals::Pllvcosel::WIDE_VCO);
            w.set_pll1pen(true);
            w.set_pll1qen(true);
        });

        // 2.5 Configure PLL1 Multipliers & Dividers (Register stores Value - 1):
        //     - VCO   = 4 MHz * 150 = 600 MHz  (DIVN1 = 149)
        //     - PLL1P = 600 MHz / 1 = 600 MHz  (DIVP1 = 0)   -> SYSCLK
        //     - PLL1Q = 600 MHz / 3 = 200 MHz  (DIVQ1 = 2)   -> Ready for XSPI1 Flash
        RCC.pll1divr1().modify(|w|
        {
            w.set_divn1(150 - 1);
            w.set_divp1(1 - 1);
            w.set_divq1(3 - 1);
            w.set_divr1(1 - 1);
        });

        // 2.6 Enable PLL1 and wait for lock
        RCC.cr().modify(|w|
        {
            w.set_pll1on(true);
        });
        while !RCC.cr().read().pll1rdy() {}

        // 2.7 Set Bus Matrix (AHB) and APB Prescalers BEFORE switching SYSCLK:
        //     - AHB (HCLK)      = 600 MHz / 2 = 300 MHz (Max allowed)
        //     - APB1/2/4/5      = 300 MHz / 2 = 150 MHz (Max allowed)
        RCC.bmcfgr().modify(|w|
        {
            w.set_bmpre(rcc_vals::Hpre::DIV2);
        });

        RCC.apbcfgr().modify(|w|
        {
            w.set_ppre1(rcc_vals::Ppre::DIV2);
            w.set_ppre2(rcc_vals::Ppre::DIV2);
            w.set_ppre4(rcc_vals::Ppre::DIV2);
            w.set_ppre5(rcc_vals::Ppre::DIV2);
        });

        // 2.8 Switch System Clock (SYSCLK) to PLL1 and verify switch completion
        RCC.cfgr().modify(|w|
        {
            w.set_sw(rcc_vals::Sw::PLL1);
        });
        while RCC.cfgr().read().sws() != rcc_vals::Sw::PLL1 {}
    }

    // 3. Configure GPIOD Pins for LD1 (PD10) and LD2 (PD13)
    fn init_leds()
    {
        // 3.1 Enable GPIOD peripheral clock on AHB4
        RCC.ahb4enr().modify(|w|
        {
            w.set_gpioden(true);
        });
        // Dummy read after enabling peripheral clock (standard Cortex-M7 pipeline sync)
        let _ = RCC.ahb4enr().read();

        // 3.2 Configure PD10 (LD1 Green) and PD13 (LD2 Yellow) as General-Purpose Push-Pull Outputs
        GPIOD.moder().modify(|w|
        {
            w.set_moder(LD1_GREEN_PIN, gpio_vals::Moder::OUTPUT);
            w.set_moder(LD2_YELLOW_PIN, gpio_vals::Moder::OUTPUT);
        });

        GPIOD.otyper().modify(|w|
        {
            w.set_ot(LD1_GREEN_PIN, gpio_vals::Ot::PUSH_PULL);
            w.set_ot(LD2_YELLOW_PIN, gpio_vals::Ot::PUSH_PULL);
        });

        GPIOD.ospeedr().modify(|w|
        {
            w.set_ospeedr(LD1_GREEN_PIN, gpio_vals::Ospeedr::LOW_SPEED);
            w.set_ospeedr(LD2_YELLOW_PIN, gpio_vals::Ospeedr::LOW_SPEED);
        });
    }
/*  --------------------------------------------------------------------------------------------------------------------------------------- */
