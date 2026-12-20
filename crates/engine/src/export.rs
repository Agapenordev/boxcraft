use super::{MachineId, Manager};
use std::path::{Path, PathBuf};

impl Manager {
    /// Export a standalone VirtualBox disk from an explicitly selected VM
    /// without changing its managed storage, inventory or power state.
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    pub fn export_vdi(&self, id: MachineId, destination: &Path) -> Result<PathBuf, String> {
        let lease = self.lease(id)?;
        if self.machine_state(id)? != "off" {
            return Err("Shut down the machine before exporting its disk".into());
        }
        lease.export_vdi(destination).map_err(|err| err.to_string())
    }

    #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
    pub fn export_vdi(&self, _: MachineId, _: &Path) -> Result<PathBuf, String> {
        Err("VDI export currently requires a BoxCraft-managed disk on Linux x86-64".into())
    }
}
