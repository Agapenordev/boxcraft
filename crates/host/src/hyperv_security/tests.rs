use super::*;
use std::cell::RefCell;
use std::collections::BTreeMap;

const VM: &str = "0A1B2C3D-0000-4000-8000-123456789ABC";

type Call = (String, String, Vec<(String, Value)>);

/// A WMI namespace as a table: a query answers by the class it names, each call is recorded and answers
/// with what `outs` holds for its method. Objects added by a call appear in later queries.
#[derive(Default)]
struct Fake {
    objects: RefCell<Vec<Object>>,
    returns: BTreeMap<&'static str, u64>,
    outs: BTreeMap<&'static str, Vec<(&'static str, Value)>>,
    /// What a successful call adds, as a guardian made by `NewByGenerateCertificates`.
    makes: BTreeMap<&'static str, Object>,
    calls: RefCell<Vec<Call>>,
}

fn object(class: &str, path: &str, props: &[(&str, Value)]) -> Object {
    Object {
        path: path.into(),
        class: class.into(),
        props: props.iter().map(|(name, value)| ((*name).to_owned(), value.clone())).collect(),
    }
}

impl Cim for Fake {
    fn query(&self, wql: &str) -> Result<Vec<Object>, String> {
        let class = wql.split(" FROM ").nth(1).and_then(|rest| rest.split_whitespace().next()).unwrap_or_default();
        Ok(self.objects.borrow().iter().filter(|o| o.class == class).cloned().collect())
    }
    fn get(&self, path: &str) -> Result<Object, String> {
        self.objects.borrow().iter().find(|o| o.path == path).cloned().ok_or(format!("no {path}"))
    }
    fn call(&self, path: &str, method: &str, args: &[(&str, Value)]) -> Result<BTreeMap<String, Value>, String> {
        let recorded = args.iter().map(|(name, value)| ((*name).to_owned(), value.clone())).collect();
        self.calls.borrow_mut().push((path.into(), method.into(), recorded));
        let code = self.returns.get(method).copied().unwrap_or(0);
        if code == 0
            && let Some(made) = self.makes.get(method)
        {
            self.objects.borrow_mut().push(made.clone());
        }
        let mut out = BTreeMap::from([("ReturnValue".to_owned(), Value::U32(code as u32))]);
        for (name, value) in self.outs.get(method).into_iter().flatten() {
            out.insert((*name).to_owned(), value.clone());
        }
        Ok(out)
    }
}

impl Fake {
    fn methods(&self) -> Vec<String> {
        self.calls.borrow().iter().map(|(_, method, _)| method.clone()).collect()
    }
    fn arg(&self, method: &str, name: &str) -> Option<Value> {
        let calls = self.calls.borrow();
        let (_, _, args) = calls.iter().find(|(_, m, _)| m == method)?;
        args.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone())
    }
}

fn hyper_v() -> Fake {
    let objects = vec![
        object(
            "Msvm_VirtualSystemSettingData",
            "vssd",
            &[
                ("VirtualSystemIdentifier", Value::Text(VM.into())),
                ("SecureBootEnabled", Value::Bool(false)),
                ("SecureBootTemplateId", Value::Text("00000000-0000-0000-0000-000000000000".into())),
            ],
        ),
        object("Msvm_VirtualSystemManagementService", "service", &[]),
        object("Msvm_SecurityService", "security-service", &[]),
        object(
            "Msvm_SecuritySettingData",
            "security",
            &[("InstanceID", Value::Text(format!("Microsoft:{VM}"))), ("TpmEnabled", Value::Bool(false))],
        ),
    ];
    Fake { objects: RefCell::new(objects), ..Default::default() }
}

fn guardian(signing: bool) -> Object {
    object(
        "MSFT_HgsGuardian",
        "guardian",
        &[("Name", Value::Text(GUARDIAN.into())), ("HasPrivateSigningKey", Value::Bool(signing))],
    )
}

fn hgs(existing: Option<Object>) -> Fake {
    let protector =
        object("MSFT_HgsKeyProtector", "", &[("RawData", Value::List([7u8, 8, 9].map(Value::U8).to_vec()))]);
    Fake {
        objects: RefCell::new(existing.into_iter().collect()),
        outs: BTreeMap::from([("NewByGuardians", vec![("cmdletOutput", Value::Object(Box::new(protector)))])]),
        makes: BTreeMap::from([("NewByGenerateCertificates", guardian(true))]),
        ..Default::default()
    }
}

fn machine(guest: &str, tpm: bool, secure_boot: SecureBoot) -> Definition {
    Definition { guest: guest.into(), tpm, secure_boot, ..Default::default() }
}

#[test]
fn saved_settings_map_to_hyper_v_and_what_it_cannot_do_is_refused() {
    let uefi = Firmware::Uefi;
    assert_eq!(plan(&machine("Other", false, SecureBoot::Off), Firmware::Bios).unwrap(), Security::default());
    // Windows gets Microsoft's Windows template, everything else the UEFI CA one that signs shim.
    let windows = plan(&machine("Windows 11", true, SecureBoot::Enforcing), uefi).unwrap();
    assert_eq!(windows, Security { tpm: true, secure_boot: Some(Template::Windows) });
    let linux = plan(&machine("Debian", false, SecureBoot::Enforcing), uefi).unwrap();
    assert_eq!(linux.secure_boot, Some(Template::UefiCa));
    assert_ne!(Template::Windows.id(), Template::UefiCa.id());
    // Hyper-V has no firmware that checks nothing, and a BIOS (Generation 1) VM has neither.
    assert_eq!(plan(&machine("Windows 11", false, SecureBoot::Capable), uefi).unwrap_err(), NO_CAPABLE);
    assert_eq!(plan(&machine("Windows 11", true, SecureBoot::Off), Firmware::Bios).unwrap_err(), NEEDS_UEFI);
}

#[test]
fn secure_boot_and_a_tpm_are_set_on_the_new_vm_in_order() {
    let hyper_v = hyper_v();
    let security = Security { tpm: true, secure_boot: Some(Template::UefiCa) };
    apply(&hyper_v, VM, security, || Ok(vec![1, 2, 3])).unwrap();
    assert_eq!(hyper_v.methods(), ["ModifySystemSettings", "SetKeyProtector", "ModifySecuritySettings"]);
    let Some(Value::Text(system)) = hyper_v.arg("ModifySystemSettings", "SystemSettings") else { panic!() };
    assert!(system.contains(r#"<PROPERTY NAME="SecureBootEnabled" TYPE="boolean"><VALUE>TRUE</VALUE>"#));
    assert!(system.contains(Template::UefiCa.id()));
    assert_eq!(hyper_v.arg("SetKeyProtector", "KeyProtector"), Some(Value::List([1u8, 2, 3].map(Value::U8).to_vec())));
    // The key protector is set before the TPM is turned on, which Hyper-V refuses without one.
    let Some(Value::Text(tpm)) = hyper_v.arg("ModifySecuritySettings", "SecuritySettingData") else { panic!() };
    assert!(tpm.contains(r#"<PROPERTY NAME="TpmEnabled" TYPE="boolean"><VALUE>TRUE</VALUE>"#));
    // Neither asked for: nothing is called, and no key protector is made.
    let untouched = super::tests::hyper_v();
    apply(&untouched, VM, Security::default(), || panic!("no key protector without a TPM")).unwrap();
    assert!(untouched.methods().is_empty());
}

#[test]
fn a_refused_step_is_an_error_that_names_what_was_not_set() {
    let mut denied = hyper_v();
    denied.returns.insert("ModifySystemSettings", 32769);
    let error = apply(&denied, VM, Security { tpm: true, secure_boot: Some(Template::Windows) }, || Ok(vec![1]));
    let error = error.unwrap_err();
    assert!(error.contains("Hyper-V Administrators") && error.contains("Secure Boot"), "{error}");
    assert!(!denied.methods().contains(&"SetKeyProtector".to_owned()), "stops at the first refusal");
    let mut no_tpm = hyper_v();
    no_tpm.returns.insert("ModifySecuritySettings", 32773);
    let error = apply(&no_tpm, VM, Security { tpm: true, secure_boot: None }, || Ok(vec![1])).unwrap_err();
    assert!(error.contains("invalid parameter") && error.contains("TPM was not turned on"), "{error}");
    // A key protector that cannot be made stops before Hyper-V is changed.
    let none = hyper_v();
    let error = apply(&none, VM, Security { tpm: true, secure_boot: None }, || Err(NO_HGS.into())).unwrap_err();
    assert_eq!(error, NO_HGS);
    assert!(none.methods().is_empty());
}

#[test]
fn the_key_protector_comes_from_the_local_guardian_made_once() {
    // No guardian yet: one is made, then owns the new key protector, with self-signed roots allowed.
    let fresh = hgs(None);
    assert_eq!(key_protector(&fresh).unwrap(), [7, 8, 9]);
    assert_eq!(fresh.methods(), ["NewByGenerateCertificates", "NewByGuardians"]);
    assert_eq!(fresh.arg("NewByGenerateCertificates", "Name"), Some(Value::Text(GUARDIAN.into())));
    assert_eq!(fresh.arg("NewByGuardians", "AllowUntrustedRoot"), Some(Value::Bool(true)));
    let Some(Value::Object(owner)) = fresh.arg("NewByGuardians", "Owner") else { panic!("the owner is an object") };
    assert_eq!(owner.path, "guardian");
    // An existing guardian is used as it is.
    let kept = hgs(Some(guardian(true)));
    key_protector(&kept).unwrap();
    assert_eq!(kept.methods(), ["NewByGuardians"]);
    // Making the guardian is refused, as without an administrator: the reason says how to get one.
    let mut refused = hgs(None);
    refused.returns.insert("NewByGenerateCertificates", 32769);
    assert_eq!(key_protector(&refused).unwrap_err(), GUARDIAN_REFUSED);
    // A guardian without its signing key cannot own one, and nothing is made with it.
    let public = hgs(Some(guardian(false)));
    assert!(key_protector(&public).unwrap_err().contains("no signing key"));
    assert!(public.methods().is_empty());
    // An answer without key bytes is not a key protector.
    let mut empty = hgs(Some(guardian(true)));
    empty.outs.clear();
    assert!(key_protector(&empty).is_err());
}
