//! Host-independent VM intent. Definitions never imply allocated resources.
use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;
pub use uuid::Uuid as MachineId;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Network {
    #[default]
    Disconnected,
    Nat,
    HostOnly,
    Bridged,
}

impl Network {
    pub const ALL: [Self; 4] = [Self::Disconnected, Self::Nat, Self::HostOnly, Self::Bridged];

    pub fn label(self) -> &'static str {
        match self {
            Self::Disconnected => "Disconnected",
            Self::Nat => "NAT",
            Self::HostOnly => "Host-only",
            Self::Bridged => "Bridged",
        }
    }
}

impl std::str::FromStr for Network {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|mode| mode.label().eq_ignore_ascii_case(value))
            .ok_or("choose disconnected, nat, host-only or bridged")
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub name: String,
    pub guest: String,
    pub cpus: u16,
    pub memory_mib: u32,
    pub disk_gib: u32,
    pub network: Network,
}

impl Default for Definition {
    fn default() -> Self {
        Self {
            name: String::new(),
            guest: "Linux".into(),
            cpus: 2,
            memory_mib: 4096,
            disk_gib: 40,
            network: Network::default(),
        }
    }
}

#[derive(Debug, Error)]
pub enum Invalid {
    #[error("{0} must have 1–80 characters without surrounding spaces or control characters")]
    Label(&'static str),
    #[error("Choose 1–1024 virtual CPUs")]
    Cpus,
    #[error("Choose 4–16777216 MiB of memory")]
    Memory,
    #[error("Choose 1–1048576 GiB of disk space")]
    Disk,
    #[error("A machine with this name already exists")]
    Duplicate,
    #[error("Missing or duplicate machine ID")]
    Identity,
    #[error("The library already contains 1024 machines")]
    Full,
}

impl Definition {
    pub fn validate(&self) -> Result<(), Invalid> {
        for (label, value) in [("Name", &self.name), ("Guest OS", &self.guest)] {
            if value.is_empty()
                || value.trim() != value
                || value.chars().count() > 80
                || value.chars().any(char::is_control)
            {
                return Err(Invalid::Label(label));
            }
        }
        if !(1..=1024).contains(&self.cpus) {
            return Err(Invalid::Cpus);
        }
        if !(4..=16_777_216).contains(&self.memory_mib) {
            return Err(Invalid::Memory);
        }
        if !(1..=1_048_576).contains(&self.disk_gib) {
            return Err(Invalid::Disk);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Machine {
    pub id: MachineId,
    pub config: Definition,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Library {
    pub machines: Vec<Machine>,
}

impl Library {
    pub fn validate(&self) -> Result<(), Invalid> {
        if self.machines.len() > 1024 {
            return Err(Invalid::Full);
        }
        let mut names = HashSet::new();
        let mut ids = HashSet::new();
        for machine in &self.machines {
            machine.config.validate()?;
            if machine.id.is_nil() || !ids.insert(machine.id) {
                return Err(Invalid::Identity);
            }
            if !names.insert(machine.config.name.to_lowercase()) {
                return Err(Invalid::Duplicate);
            }
        }
        Ok(())
    }
}
