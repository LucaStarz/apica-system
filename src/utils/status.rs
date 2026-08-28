use bitflags::bitflags;

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct ApicaStatus : u8 {
        const NONE =        0b0000_0000;
        const VM_RUNNING =  0b0000_0001;
        const SYS_RUNNING = 0b0000_0010;
    }
}

