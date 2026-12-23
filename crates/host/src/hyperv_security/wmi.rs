//! The Hyper-V and Host Guardian WMI providers through the `wmi` crate's safe API. No script host is started.
use super::{HGS, NO_HGS, Security};
use crate::gpu_partition::wmi::{connect, on_thread};

/// Give the VM Hyper-V just made, still off, the TPM and Secure Boot of `security`.
pub fn apply_to(vm: String, security: Security) -> Result<(), String> {
    on_thread(move || {
        let v2 = connect(r"root\virtualization\v2")?;
        super::apply(&v2, &vm, security, || {
            let hgs = connect(HGS).map_err(|error| {
                if error.contains("Hyper-V Administrators") { error } else { format!("{NO_HGS} ({error})") }
            })?;
            super::key_protector(&hgs)
        })
    })
}
