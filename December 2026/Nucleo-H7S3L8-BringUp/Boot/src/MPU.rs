use crate::xspi2;

/// Configure MPU Region 0 for 32 MB XSPI2 Flash at 0x7000_0000:
/// Full access, Executable (XN = 0), Normal Write-Back/Write-Allocate Cacheable memory.
/// PRIVDEFENA stays enabled so internal flash, SRAM, and peripherals keep default rules.
pub fn configure_mpu_for_xspi2(mpu: &mut cortex_m::peripheral::MPU)
{
    cortex_m::asm::dmb();

    unsafe
    {
        // Disable MPU while updating regions
        mpu.ctrl.write(0);

        // Select Region 0 -> Base Address 0x7000_0000
        mpu.rnr.write(0);
        mpu.rbar.write(xspi2::XSPI2_MEM_BASE);

        // RASR:
        //   ENABLE = 1 (bit 0)
        //   SIZE   = 24 -> 2^(24+1) = 32 MB (bits 5:1)
        //   B = 1 (bit 16), C = 1 (bit 17), S = 0 (non-shareable so Cortex-M7 D-Cache works!)
        //   TEX = 0b001 (bits 21:19) -> Normal Write-Back, Write-Allocate
        //   AP  = 0b011 (bits 26:24) -> Full access
        //   XN  = 0 (bit 28)         -> Instruction execution allowed
        const RASR_XSPI2_32MB: u32 =
            (1 << 0)      | // ENABLE
            (24 << 1)     | // 32 MB
            (1 << 16)     | // B
            (1 << 17)     | // C
            (0b001 << 19) | // TEX = 1
            (0b011 << 24);  // AP = Full Access (XN = 0)

        mpu.rasr.write(RASR_XSPI2_32MB);

        // Re-enable MPU with PRIVDEFENA (bit 2) so default map remains active everywhere else
        mpu.ctrl.write((1 << 0) | (1 << 2));
    }

    cortex_m::asm::dsb();
    cortex_m::asm::isb();
}