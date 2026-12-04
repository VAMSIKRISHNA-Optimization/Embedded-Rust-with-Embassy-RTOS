/*  IMPORTS ------------------------------------------------------------------------------------------------------------------------------- */
    // 2. Cortex-M Core Imports
    use cortex_m::peripheral::syst::SystClkSource;
    use cortex_m::peripheral::SYST;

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

 

/*  HARDWARE INITIALIZATION FUNCTIONS ----------------------------------------------------------------------------------------------------- */
// 1. Configure Power Supply (Internal LDO) & Voltage Scaling (VOS High for 600 MHz)
    pub fn init_power_and_vos0()
    {
        // 1.1 Select Internal LDO mode (LDOEN = 1, SDEN = 0, BYPASS = 0)
        // Note: PWR_CSR2 supply bits are write-once until Power-On Reset (POR)
        PWR.csr2().modify(|w|
        {
            w.set_sden(false);
            w.set_ldoen(true);
            w.set_bypass(false);
        });

        // 1.2 Wait until the selected power supply level is active and ready
        // Required before modifying PWR_CSR4.VOS
        while !PWR.sr1().read().actvosrdy() {}

        // 1.3 Step up core voltage to VOS High (required for SYSCLK > 400 MHz up to 600 MHz)
        PWR.csr4().modify(|w|
        {
            w.set_vos(pwr_vals::Vos::HIGH);
        });

        // 1.4 Wait until VOS regulator output is ready
        while !PWR.csr4().read().vosrdy() {}
    }

    // 2. Configure 24 MHz HSE + PLL1 for 600 MHz SYSCLK and 300 MHz AHB
    pub fn init_clocks_600mhz()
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

        // 2.3 Configure PLL1 (index 0) Source (24 MHz HSE) and Pre-divider (DIV6 -> 4 MHz VCO input)
        RCC.pllckselr().modify(|w|
        {
            w.set_pllsrc(rcc_vals::Pllsrc::HSE);
            w.set_divm(0, rcc_vals::Pllm::DIV6);
        });

        // 2.4 Configure PLL1 (index 0) VCO range (Wide VCO, 4-8 MHz input) and enable P & Q outputs
        RCC.pllcfgr().modify(|w|
        {
            w.set_pllrge(0, rcc_vals::Pllrge::RANGE4);
            w.set_pllvcosel(0, rcc_vals::Pllvcosel::WIDE_VCO);
            w.set_divpen(0, true);
            w.set_divqen(0, true);
        });

        // 2.5 Configure PLL1 (index 0) Multipliers & Dividers (Register stores Value - 1):
        //     - VCO   = 4 MHz * 150 = 600 MHz  (PLLN = 149)
        //     - PLL1P = 600 MHz / 1 = 600 MHz  (PLLP = 0)   -> SYSCLK
        //     - PLL1Q = 600 MHz / 3 = 200 MHz  (PLLQ = 2)   -> Ready for XSPI1 Flash
        RCC.plldivr(0).modify(|w|
        {
            w.set_plln(rcc_vals::Plln::from_bits(150 - 1));
            w.set_pllp(rcc_vals::Plldiv::from_bits(1 - 1));
            w.set_pllq(rcc_vals::Plldiv::from_bits(3 - 1));
            w.set_pllr(rcc_vals::Plldiv::from_bits(1 - 1));
        });

        // 2.6 Enable PLL1 (index 0) and wait for lock
        RCC.cr().modify(|w|
        {
            w.set_pllon(0, true);
        });
        while !RCC.cr().read().pllrdy(0) {}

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

        // 2.8 Switch System Clock (SYSCLK) to PLL1_P and verify switch completion
        RCC.cfgr().modify(|w|
        {
            w.set_sw(rcc_vals::Sw::PLL1_P);
        });
        while RCC.cfgr().read().sws() != rcc_vals::Sw::PLL1_P {}
    }
    
    // 3. Configure GPIOD Pins for LD1 (PD10) and LD2 (PD13)
    pub fn init_leds()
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

    // 4. Configure Cortex-M7 SysTick Timer for 1 ms intervals at 600 MHz
    pub fn init_systick(syst: &mut SYST)
    {
        syst.disable_counter();
        syst.set_clock_source(SystClkSource::Core);
        syst.set_reload(SYSTICK_RELOAD_1MS);
        syst.clear_current();
        syst.enable_counter();
    }

    // Blocking millisecond delay backed by SysTick hardware counter
    pub fn delay_ms(syst: &mut SYST, ms: u32)
    {
        // Reset current counter & COUNTFLAG so the first tick is a full 1 ms
        syst.clear_current();

        for _ in 0..ms
        {
            while !syst.has_wrapped() {}
        }
    }
/*  --------------------------------------------------------------------------------------------------------------------------------------- */
