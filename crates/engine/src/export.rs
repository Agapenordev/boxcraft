use super::{MachineId, Manager};
pub use boxcraft_io::storage::DiskExport;
use std::path::Path;

impl Manager {
    /// Export a standalone VirtualBox disk from an explicitly selected VM
    /// without changing its managed storage, inventory or power state.
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    pub fn export_disk(&self, id: MachineId, destination: &Path) -> Result<DiskExport, String> {
        let lease = self.lease(id)?;
        if self.machine_state(id)? != "off" {
            return Err("Shut down the machine before exporting its disk".into());
        }
        lease.export_disk(destination).map_err(|err| err.to_string())
    }

    #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
    pub fn export_disk(&self, _: MachineId, _: &Path) -> Result<DiskExport, String> {
        Err("Disk export currently requires a BoxCraft-managed disk on Linux x86-64".into())
    }
}
