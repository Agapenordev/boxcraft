//! A TPM and Secure Boot for a Hyper-V disk guest on a Generation 2 (UEFI) machine.
//!
//! The machine's saved settings are mapped onto the temporary VM while it is still off, through the
//! Hyper-V WMI provider (`root\virtualization\v2`) and the Host Guardian client's provider
//! (`root\Microsoft\Windows\Hgs`), never a script host:
//!
//! - Secure Boot: `SecureBootEnabled` and `SecureBootTemplateId` of `Msvm_VirtualSystemSettingData`, with
//!   `ModifySystemSettings`. A Windows guest gets the Microsoft Windows template, any other the Microsoft
//!   UEFI Certificate Authority template, which signs the shim most Linux distributions boot through.
//! - TPM: a key protector from the local guardian `UntrustedGuardian` (`MSFT_HgsGuardian`, made once with
//!   `NewByGenerateCertificates` when this computer has none, then `MSFT_HgsKeyProtector.NewByGuardians`
//!   with self-signed certificates allowed), set with `Msvm_SecurityService.SetKeyProtector`, then
//!   `TpmEnabled` of `Msvm_SecuritySettingData` with `ModifySecuritySettings`.
//!
//! Hyper-V keeps the TPM's state with the VM, and the VM is BoxCraft's temporary one, so the guest gets a new
//! TPM at every start. The logic runs on every host against a fake [`Cim`]; the Windows wiring is in
//! `hyperv_security/wmi.rs`.
use crate::gpu_partition::{Cim, Object, Value, embedded, literal, run, service};
use boxcraft_model::{Definition, Firmware, SecureBoot};

/// Where the Host Guardian client's provider lives.
pub const HGS: &str = r"root\Microsoft\Windows\Hgs";
/// The name Hyper-V's own tools give the local guardian of a VM that is not shielded.
pub const GUARDIAN: &str = "UntrustedGuardian";

/// The Secure Boot template a guest's firmware starts with. The identifiers are the ones `Get-VMFirmware` is
/// known to show in `SecureBootTemplateId` for these built-in templates. No Microsoft page lists them and they
/// are not yet checked on hardware; Hyper-V refuses an identifier it does not know, and the start says so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    /// Microsoft's Windows production CA only: Windows boots, other loaders are refused.
    Windows,
    /// Microsoft's UEFI CA, which signs shim and other third-party loaders.
    UefiCa,
}

impl Template {
    pub fn id(self) -> &'static str {
        match self {
            Self::Windows => "1734c6e8-3154-4dda-ba5f-a874cc483422",
            Self::UefiCa => "272e7447-90a4-4563-a4b9-8e4ab00526ce",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Windows => "Microsoft Windows",
            Self::UefiCa => "Microsoft UEFI Certificate Authority",
        }
    }
}

/// What a start gives the temporary VM.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Security {
    pub tpm: bool,
    pub secure_boot: Option<Template>,
}

impl Security {
    pub fn wanted(self) -> bool {
        self.tpm || self.secure_boot.is_some()
    }
}

pub const NEEDS_UEFI: &str = "A TPM and Secure Boot need a UEFI (Generation 2) Hyper-V machine, and this one has BIOS. Turn the TPM and Secure Boot off in Settings → Security, or make a UEFI machine.";
pub const NO_CAPABLE: &str = "Hyper-V has no Secure Boot that checks no signatures. Choose Enforcing or Off in Settings → Security (edit --secure-boot enforcing or off).";

/// The saved settings as Hyper-V takes them, or why this start is refused. `firmware` is the resolved one.
pub fn plan(config: &Definition, firmware: Firmware) -> Result<Security, String> {
    let secure_boot = match config.secure_boot {
        SecureBoot::Off => None,
        SecureBoot::Capable => return Err(NO_CAPABLE.into()),
        SecureBoot::Enforcing if config.guest.trim().to_ascii_lowercase().starts_with("windows") => {
            Some(Template::Windows)
        }
        SecureBoot::Enforcing => Some(Template::UefiCa),
    };
    let security = Security { tpm: config.tpm, secure_boot };
    if security.wanted() && firmware != Firmware::Uefi {
        return Err(NEEDS_UEFI.into());
    }
    Ok(security)
}

pub const GUARDIAN_REFUSED: &str = "Windows did not let BoxCraft make the local key protector guardian (UntrustedGuardian) that a Hyper-V TPM needs. Hyper-V Administrators membership may not be enough for this: an administrator can make it once, by turning on the TPM of any Generation 2 VM in Hyper-V Manager (Settings → Security), then start this machine again. BoxCraft never elevates itself. Or turn the TPM off in Settings → Security.";
pub const NO_HGS: &str = "This Windows has no Host Guardian client (root\\Microsoft\\Windows\\Hgs), which a Hyper-V TPM needs for its key protector. Turn the TPM off in Settings → Security.";

/// The local guardian, made when there is none. Only one that holds its signing key can own a key protector.
fn guardian(hgs: &dyn Cim) -> Result<Object, String> {
    let name = literal(GUARDIAN)?;
    let find = || -> Result<Option<Object>, String> {
        Ok(hgs.query(&format!("SELECT * FROM MSFT_HgsGuardian WHERE Name = {name}"))?.into_iter().next())
    };
    let found = match find()? {
        Some(found) => found,
        None => {
            let args = [("Name", Value::Text(GUARDIAN.into())), ("GenerateCertificates", Value::Bool(true))];
            run(hgs, "MSFT_HgsGuardian", "NewByGenerateCertificates", &args)
                .map_err(|_| GUARDIAN_REFUSED.to_owned())?;
            find()?.ok_or(GUARDIAN_REFUSED)?
        }
    };
    if found.props.get("HasPrivateSigningKey") != Some(&Value::Bool(true)) {
        return Err(format!(
            "The local guardian {GUARDIAN} on this computer has no signing key, so it cannot own a key protector. Turn the TPM off in Settings → Security."
        ));
    }
    Ok(found)
}

/// A new key protector owned by the local guardian, as raw bytes for Hyper-V.
pub fn key_protector(hgs: &dyn Cim) -> Result<Vec<u8>, String> {
    let owner = guardian(hgs)?;
    let args = [
        ("Owner", Value::Object(Box::new(owner))),
        ("AllowUntrustedRoot", Value::Bool(true)),
        ("AllowExpired", Value::Bool(false)),
    ];
    let out = run(hgs, "MSFT_HgsKeyProtector", "NewByGuardians", &args)?;
    let raw = match out.get("cmdletOutput") {
        Some(Value::Object(protector)) => match protector.props.get("RawData") {
            Some(Value::List(bytes)) => bytes.iter().filter_map(|b| u8::try_from(b.number()?).ok()).collect(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    if raw.is_empty() {
        return Err("The Host Guardian client made no key protector for the TPM.".into());
    }
    Ok(raw)
}

/// Give the VM Hyper-V just made, still off, Secure Boot and a TPM as `security` says. `key` makes the TPM's
/// key protector and is only called for a TPM. Nothing else about the VM changes.
pub fn apply(
    v2: &dyn Cim,
    vm: &str,
    security: Security,
    key: impl FnOnce() -> Result<Vec<u8>, String>,
) -> Result<(), String> {
    let id = literal(vm)?;
    if let Some(template) = security.secure_boot {
        let mut system = v2
            .query(&format!(
                "SELECT * FROM Msvm_VirtualSystemSettingData WHERE VirtualSystemIdentifier = {id} AND VirtualSystemType = 'Microsoft:Hyper-V:System:Realized'"
            ))?
            .into_iter()
            .next()
            .ok_or("Hyper-V did not list the new VM")?;
        system.props.insert("SecureBootEnabled".into(), Value::Bool(true));
        system.props.insert("SecureBootTemplateId".into(), Value::Text(template.id().into()));
        let manager = service(v2)?;
        run(v2, &manager.path, "ModifySystemSettings", &[("SystemSettings", Value::Text(embedded(&system)))])
            .map_err(|error| format!("{error} Secure Boot with the {} template was not set.", template.name()))?;
    }
    if security.tpm {
        let prefix = literal(&format!("Microsoft:{vm}%"))?;
        let mut settings = v2
            .query(&format!("SELECT * FROM Msvm_SecuritySettingData WHERE InstanceID LIKE {prefix}"))?
            .into_iter()
            .next()
            .ok_or("Hyper-V lists no security settings for the new VM, so it cannot have a TPM. Generation 2 VMs on Windows 10 1703 and later have them.")?;
        let security_service = v2
            .query("SELECT * FROM Msvm_SecurityService")?
            .into_iter()
            .next()
            .ok_or("Hyper-V's security service is not available, so the VM cannot have a TPM.")?;
        let bytes = key()?;
        let protector = Value::List(bytes.into_iter().map(Value::U8).collect());
        let wrapped = Value::Text(embedded(&settings));
        run(
            v2,
            &security_service.path,
            "SetKeyProtector",
            &[("SecuritySettingData", wrapped), ("KeyProtector", protector)],
        )
        .map_err(|error| format!("{error} The TPM's key protector was not set."))?;
        settings.props.insert("TpmEnabled".into(), Value::Bool(true));
        let enabled = [("SecuritySettingData", Value::Text(embedded(&settings)))];
        run(v2, &security_service.path, "ModifySecuritySettings", &enabled)
            .map_err(|error| format!("{error} The TPM was not turned on."))?;
    }
    Ok(())
}

#[cfg(target_os = "windows")]
#[path = "hyperv_security/wmi.rs"]
mod wmi;
#[cfg(target_os = "windows")]
pub use wmi::apply_to;

#[cfg(test)]
#[path = "hyperv_security/tests.rs"]
mod tests;
