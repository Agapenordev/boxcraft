use super::*;
use crate::gpu_partition::{Cim, Object, Value};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

fn me() -> Ids {
    Ids { uid: 1000, groups: vec![1000, 108] }
}

/// An ACL file and its includes, as a table of file contents.
fn files(table: &[(&str, &str)]) -> impl Fn(&Path) -> std::io::Result<String> {
    let table: BTreeMap<PathBuf, String> = table.iter().map(|(p, t)| (PathBuf::from(p), (*t).to_owned())).collect();
    move |path| table.get(path).cloned().ok_or_else(|| std::io::ErrorKind::NotFound.into())
}

fn verdict(table: &[(&str, &str)], bridge: &str) -> Acl {
    acl(Path::new(ACL_FILE), bridge, &files(table))
}

#[test]
fn the_acl_allows_a_bridge_only_by_an_allow_line_and_leaves_conflicts_to_the_helper() {
    assert_eq!(verdict(&[(ACL_FILE, "# lab\nallow br0\n")], "br0"), Acl::Allowed);
    assert_eq!(verdict(&[(ACL_FILE, "allow all\n")], "virbr1"), Acl::Allowed);
    // A comment, another bridge, a prefix of the name and a missing file allow nothing.
    for text in ["# allow br0\n", "allow br1\n", "allow br\n"] {
        assert_eq!(verdict(&[(ACL_FILE, text)], "br0"), Acl::NotListed { denied: false }, "{text}");
    }
    assert_eq!(verdict(&[], "br0"), Acl::NotListed { denied: false });
    assert_eq!(verdict(&[(ACL_FILE, "deny br0\n")], "br0"), Acl::NotListed { denied: true });
    assert_eq!(verdict(&[(ACL_FILE, "deny all\nallow br0\n")], "br0"), Acl::Both);
    // An include counts as its lines. One that cannot be read, or that never ends, leaves it to the helper.
    let include = [(ACL_FILE, "include /etc/qemu/lab.conf\n"), ("/etc/qemu/lab.conf", "allow br0\n")];
    assert_eq!(verdict(&include, "br0"), Acl::Allowed);
    assert!(matches!(verdict(&include[..1], "br0"), Acl::Unreadable(why) if why.contains("lab.conf")));
    let looped = [(ACL_FILE, "include /etc/qemu/bridge.conf\n")];
    assert!(matches!(verdict(&looped, "br0"), Acl::Unreadable(why) if why.contains("8 deep")));
}

#[test]
fn the_account_is_read_with_its_effective_ids_and_supplementary_groups() {
    let status = "Name:\tboxcraft\nUid:\t1000\t1001\t1001\t1001\nGid:\t100\t200\t200\t200\nGroups:\t4 24 108\n";
    assert_eq!(Ids::parse(status), Some(Ids { uid: 1001, groups: vec![200, 4, 24, 108] }));
    assert_eq!(Ids::parse("Name:\tx\n"), None);
}

#[test]
fn the_helper_must_be_setuid_root_and_runnable_by_this_account() {
    let path = Path::new("/usr/lib/qemu/qemu-bridge-helper");
    let kvm = |gid: u32| if gid == 108 { "kvm".to_owned() } else { gid.to_string() };
    let setuid = |gid, mode: u32| Mode { uid: 0, gid, mode: 0o100000 | 0o4000 | mode };
    assert_eq!(helper_refusal(path, setuid(0, 0o755), &me(), &kvm), None);
    // Debian's way: setuid root, runnable by one group.
    assert_eq!(helper_refusal(path, setuid(108, 0o750), &me(), &kvm), None);
    let outsider = Ids { uid: 1000, groups: vec![1000] };
    let why = helper_refusal(path, setuid(108, 0o750), &outsider, &kvm).unwrap();
    assert!(why.contains("group kvm"), "{why}");
    for plain in [Mode { uid: 0, gid: 0, mode: 0o100755 }, Mode { uid: 1000, gid: 0, mode: 0o104755 }] {
        let why = helper_refusal(path, plain, &me(), &kvm).unwrap();
        assert!(why.contains("chmod u+s /usr/lib/qemu/qemu-bridge-helper"), "{why}");
    }
}

#[test]
fn helpers_beside_the_qemu_in_use_are_tried_before_the_system_ones() {
    let found = helper_candidates(Some(Path::new("/opt/qemu/bin/qemu-system-x86_64")));
    assert_eq!(found[0], Path::new("/opt/qemu/libexec/qemu-bridge-helper"));
    assert!(found.contains(&PathBuf::from("/usr/libexec/qemu-bridge-helper")));
    let system = helper_candidates(Some(Path::new("/usr/bin/qemu-system-x86_64")));
    assert_eq!(system.iter().filter(|p| p.ends_with("libexec/qemu-bridge-helper")).count(), 1);
}

/// A `/sys/class/net` entry with the given files and folders.
fn device(root: &Path, name: &str, files: &[(&str, &str)], dirs: &[&str]) -> PathBuf {
    let dir = root.join(name);
    fs::create_dir_all(&dir).unwrap();
    for (file, text) in files {
        fs::write(dir.join(file), text).unwrap();
    }
    for sub in dirs {
        fs::create_dir(dir.join(sub)).unwrap();
    }
    dir
}

#[test]
fn bridges_and_owned_taps_are_offered_and_everything_else_is_refused_or_left_out() {
    let sys = tempfile::tempdir().unwrap();
    let helper = Ok(Helper { path: "/usr/lib/qemu/qemu-bridge-helper".into(), refused: None });
    let allowed = |name: &str| if name == "br0" { Acl::Allowed } else { Acl::NotListed { denied: false } };
    let look = |dir: &Path, name: &str, helper: &Result<Helper, String>| interface(dir, name, &me(), &allowed, helper);

    let br0 = device(sys.path(), "br0", &[], &["bridge"]);
    assert_eq!(look(&br0, "br0", &helper).unwrap().refused, None);
    let virbr0 = device(sys.path(), "virbr0", &[], &["bridge"]);
    let why = look(&virbr0, "virbr0", &helper).unwrap().refused.unwrap();
    assert!(why.ends_with("allow virbr0"), "{why}");
    // Without a usable helper no bridge can be joined, whatever the ACL says.
    let unusable = Ok(Helper { refused: Some("not setuid".into()), ..helper.clone().unwrap() });
    assert_eq!(look(&br0, "br0", &unusable).unwrap().refused.as_deref(), Some("not setuid"));
    assert!(look(&br0, "br0", &Err("no helper".into())).unwrap().refused.is_some());

    // A persistent tap this account owns, or whose group it is in, opens without the helper.
    let tap = |name, owner: &str, group: &str| {
        device(sys.path(), name, &[("tun_flags", "0x1002"), ("owner", owner), ("group", group)], &[])
    };
    let mine = look(&tap("tap0", "1000", "-1"), "tap0", &Err("no helper".into())).unwrap();
    assert_eq!((mine.kind, mine.refused.as_deref()), (UplinkKind::Tap, None));
    assert!(mine.note.unwrap().contains("not attached to a bridge"));
    let ported = tap("tap1", "-1", "108");
    fs::create_dir(ported.join("master")).unwrap();
    assert_eq!(look(&ported, "tap1", &helper).unwrap().note, None);
    for (name, owner, group) in [("tap2", "1001", "-1"), ("tap3", "-1", "-1"), ("tap4", "1000", "50")] {
        let why = look(&tap(name, owner, group), name, &helper).unwrap().refused.unwrap();
        assert!(why.contains(&format!("ip tuntap add {name} mode tap user")), "{why}");
    }
    // A tun device carries no Ethernet, and a plain adapter is not something to join.
    assert_eq!(look(&device(sys.path(), "tun0", &[("tun_flags", "0x1001")], &[]), "tun0", &helper), None);
    assert_eq!(look(&device(sys.path(), "eth0", &[("address", "52:54:00:00:00:01")], &[]), "eth0", &helper), None);
}

fn uplink(name: &str, kind: UplinkKind, refused: Option<&str>) -> Uplink {
    Uplink { name: name.into(), kind, refused: refused.map(str::to_owned), note: None, path: format!("path-{name}") }
}

#[test]
fn a_start_names_what_it_joins_and_is_told_what_it_could_choose() {
    let host = Bridging {
        supported: true,
        uplinks: vec![
            uplink("br0", UplinkKind::Bridge, None),
            uplink("virbr0", UplinkKind::Bridge, Some("add allow virbr0")),
            uplink("tap0", UplinkKind::Tap, None),
        ],
        ..Default::default()
    };
    assert_eq!(host.choose(" br0 ").unwrap().name, "br0");
    assert_eq!(host.choose("virbr0").unwrap_err(), "add allow virbr0");
    for missing in ["", "wlan0"] {
        let why = host.choose(missing).unwrap_err();
        assert!(why.ends_with("Choose one of: br0, tap0."), "{why}");
    }
    let mac = Bridging::refused(MAC);
    assert_eq!(mac.choose("en0").unwrap_err(), MAC);
    let none = Bridging { supported: true, refused: Some(hyperv::NONE.into()), ..Default::default() };
    assert!(none.choose("LAN").unwrap_err().ends_with(hyperv::NONE));
}

#[test]
fn a_linux_uplink_becomes_a_netdev_without_scripts() {
    let helper = Path::new("/usr/lib/qemu/qemu-bridge-helper");
    let br = uplink("br,0", UplinkKind::Bridge, None);
    assert_eq!(netdev(&br, Some(helper)).unwrap(), "bridge,id=nat0,br=br,,0,helper=/usr/lib/qemu/qemu-bridge-helper");
    assert!(netdev(&br, None).is_err());
    let tap = uplink("tap0", UplinkKind::Tap, None);
    assert_eq!(netdev(&tap, None).unwrap(), "tap,id=nat0,ifname=tap0,script=,downscript=");
}

/// Hyper-V as answers to query fragments, first match wins, and a log of method calls.
#[derive(Default)]
struct Fake {
    switches: Vec<Object>,
    answers: Vec<(String, Vec<Object>)>,
    objects: Vec<Object>,
    calls: RefCell<Vec<(String, BTreeMap<String, Value>)>>,
}

fn object(class: &str, path: &str, props: &[(&str, Value)]) -> Object {
    Object {
        path: path.into(),
        class: class.into(),
        props: props.iter().map(|(name, value)| ((*name).to_owned(), value.clone())).collect(),
    }
}

fn text(value: &str) -> Value {
    Value::Text(value.into())
}

impl Fake {
    fn answer(&mut self, fragment: &str, objects: Vec<Object>) {
        self.answers.push((fragment.into(), objects));
    }

    /// A primordial pool whose default settings are `default`.
    fn pool(&mut self, subtype: &str, default: Object) {
        let tag = subtype.rsplit(':').next().unwrap().replace(' ', "-");
        self.answer(&format!("'{subtype}'"), vec![object("Msvm_ResourcePool", &format!("pool-{tag}"), &[])]);
        self.answer(
            &format!("{{pool-{tag}}}"),
            vec![object("Msvm_AllocationCapabilities", &format!("caps-{tag}"), &[])],
        );
        let link = object(
            "Msvm_SettingsDefineCapabilities",
            "",
            &[("ValueRole", Value::U16(0)), ("PartComponent", text(&default.path))],
        );
        self.answer(&format!("{{caps-{tag}}}"), vec![link]);
        self.objects.push(default);
    }
}

impl Cim for Fake {
    fn query(&self, wql: &str) -> Result<Vec<Object>, String> {
        if wql == "SELECT * FROM Msvm_VirtualEthernetSwitch" {
            return Ok(self.switches.clone());
        }
        Ok(self.answers.iter().find(|(fragment, _)| wql.contains(fragment)).map(|(_, o)| o.clone()).unwrap_or_default())
    }
    fn get(&self, path: &str) -> Result<Object, String> {
        self.objects.iter().find(|o| o.path == path).cloned().ok_or(format!("no {path}"))
    }
    fn call(&self, _path: &str, method: &str, args: &[(&str, Value)]) -> Result<BTreeMap<String, Value>, String> {
        let args: BTreeMap<_, _> = args.iter().map(|(n, v)| ((*n).to_owned(), v.clone())).collect();
        let n = self.calls.borrow().len();
        self.calls.borrow_mut().push((method.into(), args));
        Ok(BTreeMap::from([
            ("ReturnValue".to_owned(), Value::U32(0)),
            ("ResultingResourceSettings".to_owned(), Value::List(vec![text(&format!("added-{n}"))])),
        ]))
    }
}

/// A switch with a port on `resource`, a physical adapter for External, a host adapter for Internal, none for Private.
fn switch(fake: &mut Fake, name: &str, id: &str, resource: Option<&str>) {
    let path = format!("switch-{id}");
    fake.answer(
        &format!("VirtualSystemIdentifier = '{id}'"),
        vec![object("Msvm_VirtualEthernetSwitchSettingData", &format!("vsssd-{id}"), &[])],
    );
    let ports = resource
        .map(|class| {
            object(
                "Msvm_EthernetPortAllocationSettingData",
                "",
                &[(
                    "HostResource",
                    Value::List(vec![text(&format!(r#"\\HOST\root\virtualization\v2:{class}.DeviceID="x""#))]),
                )],
            )
        })
        .into_iter()
        .collect();
    fake.answer(&format!("{{vsssd-{id}}}"), ports);
    fake.switches.push(object("Msvm_VirtualEthernetSwitch", &path, &[("ElementName", text(name)), ("Name", text(id))]));
}

#[test]
fn only_an_external_switch_other_than_the_default_switch_is_offered() {
    let mut fake = Fake::default();
    switch(&mut fake, "LAN", "11111111-1111-1111-1111-111111111111", Some("Msvm_ExternalEthernetPort"));
    switch(&mut fake, "Lab", "22222222-2222-2222-2222-222222222222", Some("Msvm_InternalEthernetPort"));
    switch(&mut fake, "Default Switch", "c08cb7b8-9b3c-408e-8e30-5e16a3aeb444", Some("Msvm_InternalEthernetPort"));
    switch(&mut fake, "Isolated", "33333333-3333-3333-3333-333333333333", None);
    let found = hyperv::report(Ok(&fake));
    assert!(found.supported && found.refused.is_none() && !found.verified);
    let names: Vec<_> = found.uplinks.iter().map(|u| (u.name.as_str(), u.refused.is_none())).collect();
    assert_eq!(names, [("Default Switch", false), ("Isolated", false), ("LAN", true), ("Lab", false)]);
    assert_eq!(found.choose("LAN").unwrap().path, "switch-11111111-1111-1111-1111-111111111111");
    assert!(found.choose("Default Switch").unwrap_err().contains("Choose NAT"));
    assert!(found.choose("Lab").unwrap_err().contains("not an External switch"));

    // No External switch: the reason says how an administrator makes one. No Hyper-V: its reason stands.
    let mut internal_only = Fake::default();
    switch(&mut internal_only, "Lab", "22222222-2222-2222-2222-222222222222", Some("Msvm_InternalEthernetPort"));
    assert_eq!(hyperv::report(Ok(&internal_only)).refused.as_deref(), Some(hyperv::NONE));
    let off = hyperv::report(Err("Hyper-V is not available".into()));
    assert!(!off.supported && off.choose("LAN").unwrap_err().contains("not available"));
}

#[test]
fn the_adapter_is_added_then_connected_to_the_chosen_switch() {
    const VM: &str = "0A1B2C3D-0000-4000-8000-123456789ABC";
    let mut fake = Fake::default();
    fake.answer(
        &format!("VirtualSystemIdentifier = '{VM}'"),
        vec![object("Msvm_VirtualSystemSettingData", "vssd", &[])],
    );
    fake.answer(
        "Msvm_VirtualSystemManagementService",
        vec![object("Msvm_VirtualSystemManagementService", "vsms", &[])],
    );
    let port = |class, path| object(class, path, &[("Address", text("")), ("StaticMacAddress", Value::Bool(false))]);
    fake.pool(
        "Microsoft:Hyper-V:Synthetic Ethernet Port",
        port("Msvm_SyntheticEthernetPortSettingData", "default-synthetic"),
    );
    fake.pool(
        "Microsoft:Hyper-V:Emulated Ethernet Port",
        port("Msvm_EmulatedEthernetPortSettingData", "default-emulated"),
    );
    fake.pool(
        "Microsoft:Hyper-V:Ethernet Connection",
        object("Msvm_EthernetPortAllocationSettingData", "default-connection", &[]),
    );

    for (legacy, class) in
        [(false, "Msvm_SyntheticEthernetPortSettingData"), (true, "Msvm_EmulatedEthernetPortSettingData")]
    {
        fake.calls.borrow_mut().clear();
        hyperv::connect(&fake, VM, "switch-lan", "52:54:00:a1:b2:c3", legacy).unwrap();
        let calls = fake.calls.borrow();
        assert_eq!(calls.len(), 2);
        assert!(
            calls
                .iter()
                .all(|(method, args)| method == "AddResourceSettings" && args["AffectedConfiguration"] == text("vssd"))
        );
        let sent = |index: usize| match &calls[index].1["ResourceSettings"] {
            Value::List(items) => items[0].text().unwrap().to_owned(),
            other => panic!("{other:?}"),
        };
        let adapter = sent(0);
        assert!(adapter.contains(class) && adapter.contains("525400A1B2C3"), "{adapter}");
        assert_eq!(adapter.contains("VirtualSystemIdentifiers"), !legacy, "{adapter}");
        // The cable's end is the adapter Hyper-V just made, and its other end the switch.
        let cable = sent(1);
        assert!(cable.contains("added-0") && cable.contains("switch-lan"), "{cable}");
    }
}
