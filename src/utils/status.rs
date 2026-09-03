use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use bitflags::bitflags;

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct ApicaStatus : u8 {
        const NONE =        0b0000_0000;
        const VM_RUNNING =  0b0000_0001;
        const SYS_RUNNING = 0b0000_0010;
    }
}

pub struct SystemApicaStatus {
    status: Arc<AtomicU8>,
}

impl SystemApicaStatus {
    pub fn is_system_running(&self) -> bool {
        let apica_status = ApicaStatus::from_bits_truncate(self.status.load(Ordering::Relaxed));
        apica_status.contains(ApicaStatus::SYS_RUNNING)
    }
    
    pub fn set_vm_running(&self) {
        self.status.fetch_or(ApicaStatus::VM_RUNNING.bits(), Ordering::Relaxed);
    }
    
    pub fn set_finished(&self) {
        self.status.fetch_and(ApicaStatus::NONE.bits(), Ordering::Relaxed);
    }
}

pub struct VMApicaStatus {
    status: Arc<AtomicU8>,
}

impl VMApicaStatus {
    pub fn is_system_running(&self) -> bool {
        let apica_status = ApicaStatus::from_bits_truncate(self.status.load(Ordering::Relaxed));
        apica_status.contains(ApicaStatus::SYS_RUNNING)
    }
    
    pub fn is_vm_running(&self) -> bool {
        let apica_status = ApicaStatus::from_bits_truncate(self.status.load(Ordering::Relaxed));
        apica_status.contains(ApicaStatus::VM_RUNNING)
    }
    
    pub fn set_vm_running(&self) {
        self.status.fetch_or(ApicaStatus::VM_RUNNING.bits(), Ordering::Relaxed);
    }
}

pub fn create_status() -> (SystemApicaStatus, VMApicaStatus) {
    let status = Arc::new(AtomicU8::new(ApicaStatus::SYS_RUNNING.bits()));
    let vm_status = Arc::clone(&status);
    
    (SystemApicaStatus { status }, VMApicaStatus { status: vm_status })
}
