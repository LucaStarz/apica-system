use bitflags::bitflags;

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct VMRights : u8 {
        const NONE =                0b0000_0000;
        const MOD =                 0b0000_0001;
        const APP =                 0b0000_0010;
        const MAIN_MENU =           0b0000_0100;
    }
}