//! Description complète d'une VM (façon VirtualBox) et génération du XML libvirt.

use rand::Rng;
use serde::{Deserialize, Serialize};

fn d_true() -> bool { true }
fn d_one() -> u32 { 1 }

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct VmDisk {
    /// chemin du fichier image (rempli automatiquement à la création)
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub size_gb: u64,
    #[serde(default = "fmt_qcow2")]
    pub format: String, // qcow2 | raw
    #[serde(default = "bus_virtio")]
    pub bus: String, // virtio | sata | scsi | ide | usb
    #[serde(default = "cache_default")]
    pub cache: String, // none | writeback | writethrough | unsafe
    #[serde(default)]
    pub boot_order: Option<u32>,
    #[serde(default = "d_true")]
    pub discard: bool,
    /// disque physique entier passé à la VM (/dev/disk/by-id/...)
    #[serde(default)]
    pub passthrough: bool,
}
fn fmt_qcow2() -> String { "qcow2".into() }
fn bus_virtio() -> String { "virtio".into() }
fn cache_default() -> String { "writeback".into() }

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct VmCdrom {
    #[serde(default)]
    pub iso: Option<String>,
    #[serde(default = "bus_sata")]
    pub bus: String,
    #[serde(default)]
    pub boot_order: Option<u32>,
}
fn bus_sata() -> String { "sata".into() }

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct VmNic {
    /// nat | bridged | hostonly | internal  (les 4 modes de VirtualBox)
    pub mode: String,
    /// réseau libvirt (nat, hostonly, internal)
    #[serde(default)]
    pub network: String,
    /// pont hôte (bridged)
    #[serde(default)]
    pub bridge: String,
    #[serde(default = "nic_model")]
    pub model: String, // virtio | e1000e | e1000 | rtl8139
    #[serde(default)]
    pub mac: String,
    #[serde(default = "d_true")]
    pub connected: bool,
    #[serde(default)]
    pub boot_order: Option<u32>,
}
fn nic_model() -> String { "virtio".into() }

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct UsbDev {
    pub vendor: String,
    pub product: String,
    #[serde(default)]
    pub label: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PciDev {
    /// 0000:01:00.0
    pub address: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub rom_bar: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct VmConfig {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "os_linux")]
    pub os_type: String, // linux | windows | other
    #[serde(default = "mem_default")]
    pub memory_mb: u64,
    #[serde(default = "d_one")]
    pub sockets: u32,
    #[serde(default = "cores_default")]
    pub cores: u32,
    #[serde(default = "d_one")]
    pub threads: u32,
    #[serde(default = "cpu_mode")]
    pub cpu_mode: String, // host-passthrough | host-model | qemu64
    #[serde(default = "machine_default")]
    pub machine: String, // q35 | pc
    #[serde(default = "fw_default")]
    pub firmware: String, // uefi | bios
    #[serde(default)]
    pub secure_boot: bool,
    #[serde(default)]
    pub tpm: bool,
    #[serde(default)]
    pub disks: Vec<VmDisk>,
    #[serde(default)]
    pub cdroms: Vec<VmCdrom>,
    #[serde(default)]
    pub nics: Vec<VmNic>,
    #[serde(default = "display_default")]
    pub display: String, // vnc | spice | none
    #[serde(default = "video_default")]
    pub video: String, // virtio | qxl | vga | bochs | cirrus | none
    #[serde(default = "vram_default")]
    pub vram_mb: u32,
    #[serde(default)]
    pub sound: String, // "" | ich9 | ich6 | ac97
    #[serde(default)]
    pub usb: Vec<UsbDev>,
    #[serde(default)]
    pub pci: Vec<PciDev>,
    #[serde(default)]
    pub autostart: bool,
    #[serde(default = "clock_default")]
    pub clock: String, // utc | localtime
    #[serde(default = "d_true")]
    pub boot_menu: bool,
    #[serde(default)]
    pub hyperv: bool,
    #[serde(default = "d_true")]
    pub balloon: bool,
    #[serde(default)]
    pub nested_virt: bool,
    #[serde(default)]
    pub hugepages: bool,
    /// Ordre de démarrage simple (si aucun ordre par périphérique) : ["cdrom","hd","network"]
    #[serde(default)]
    pub boot: Vec<String>,
    #[serde(default)]
    pub uuid: String,
    /// mot de passe SPICE (généré automatiquement) — le port SPICE reste en plus fermé par le pare-feu
    #[serde(default)]
    pub spice_password: String,
    /// en cas de plantage du système invité : restart | destroy
    #[serde(default = "crash_default")]
    pub on_crash: String,
    /// chien de garde matériel : redémarre la VM si l'invité ne répond plus
    #[serde(default)]
    pub watchdog: bool,
    /// relancer la VM si elle s'arrête sans que vous l'ayez demandé (comme la politique « always » de Docker)
    #[serde(default)]
    pub keep_running: bool,
    /// ordre et délai de démarrage automatique (secondes après la VM précédente)
    #[serde(default)]
    pub autostart_order: u32,
    #[serde(default)]
    pub autostart_delay: u32,
    /// modèle utilisé à la création (debian13, win11…)
    #[serde(default)]
    pub template: String,
}
fn crash_default() -> String { "restart".into() }
fn os_linux() -> String { "linux".into() }
fn mem_default() -> u64 { 2048 }
fn cores_default() -> u32 { 2 }
fn cpu_mode() -> String { "host-passthrough".into() }
fn machine_default() -> String { "q35".into() }
fn fw_default() -> String { "uefi".into() }
fn display_default() -> String { "vnc".into() }
fn video_default() -> String { "virtio".into() }
fn vram_default() -> u32 { 16 }
fn clock_default() -> String { "utc".into() }

pub fn random_mac() -> String {
    let mut r = rand::thread_rng();
    format!("52:54:00:{:02x}:{:02x}:{:02x}", r.gen::<u8>(), r.gen::<u8>(), r.gen::<u8>())
}

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\'', "&apos;").replace('"', "&quot;")
}

fn target_dev(bus: &str, counters: &mut [u8; 4]) -> String {
    let (prefix, i) = match bus {
        "virtio" => ("vd", 0),
        "ide" => ("hd", 2),
        "sata" | "scsi" | "usb" => ("sd", 1),
        _ => ("sd", 1),
    };
    let letter = (b'a' + counters[i]) as char;
    counters[i] += 1;
    format!("{prefix}{letter}")
}

impl VmConfig {
    pub fn vcpus(&self) -> u32 {
        (self.sockets.max(1) * self.cores.max(1) * self.threads.max(1)).max(1)
    }

    /// Complète les valeurs manquantes (MAC, UUID, réseaux par défaut)
    pub fn normalize(&mut self) {
        if self.uuid.is_empty() {
            self.uuid = uuid::Uuid::new_v4().to_string();
        }
        if self.display == "spice" && self.spice_password.len() < 12 {
            use rand::distributions::{Alphanumeric, DistString};
            self.spice_password = Alphanumeric.sample_string(&mut rand::thread_rng(), 16);
        }
        for n in self.nics.iter_mut() {
            if n.mac.is_empty() {
                n.mac = random_mac();
            }
            match n.mode.as_str() {
                "bridged" if n.bridge.is_empty() => n.bridge = "br0".into(),
                "nat" if n.network.is_empty() => n.network = "default".into(),
                "hostonly" if n.network.is_empty() => n.network = "hostonly".into(),
                "internal" if n.network.is_empty() => n.network = "intnet".into(),
                _ => {}
            }
        }
        if self.machine == "pc" {
            // i440fx n'a pas de contrôleur SATA par défaut : on bascule en IDE
            for c in self.cdroms.iter_mut() {
                if c.bus == "sata" { c.bus = "ide".into(); }
            }
            for d in self.disks.iter_mut() {
                if d.bus == "sata" { d.bus = "ide".into(); }
            }
            self.secure_boot = false;
        }
        if self.firmware != "uefi" {
            self.secure_boot = false;
        }
        if self.os_type == "windows" && self.clock.is_empty() {
            self.clock = "localtime".into();
        }
    }

    pub fn to_xml(&self) -> String {
        let uefi = self.firmware == "uefi";
        let per_dev_boot = self.disks.iter().any(|d| d.boot_order.is_some())
            || self.cdroms.iter().any(|c| c.boot_order.is_some())
            || self.nics.iter().any(|n| n.boot_order.is_some());
        let mut x = String::new();
        // sans /dev/kvm (NAS lui-même dans une VM sans virtualisation imbriquée) : émulation, plus lente mais qui marche
        let kvm = std::path::Path::new("/dev/kvm").exists();
        x += &format!("<domain type='{}'>\n  <name>{}</name>\n  <uuid>{}</uuid>\n", if kvm { "kvm" } else { "qemu" }, esc(&self.name), esc(&self.uuid));
        x += &format!("  <description>{}</description>\n", esc(&self.description));
        x += &format!(
            "  <metadata><nasbyoni:vm xmlns:nasbyoni='https://nasbyoni/vm'><nasbyoni:os>{}</nasbyoni:os></nasbyoni:vm></metadata>\n",
            esc(&self.os_type)
        );
        x += &format!("  <memory unit='MiB'>{0}</memory>\n  <currentMemory unit='MiB'>{0}</currentMemory>\n", self.memory_mb);
        if self.hugepages {
            x += "  <memoryBacking><hugepages/></memoryBacking>\n";
        }
        x += &format!("  <vcpu placement='static'>{}</vcpu>\n", self.vcpus());

        // --- os / firmware
        if uefi {
            x += "  <os firmware='efi'>\n";
        } else {
            x += "  <os>\n";
        }
        let machine = if self.machine == "pc" { "pc" } else { "q35" };
        x += &format!("    <type arch='x86_64' machine='{machine}'>hvm</type>\n");
        if uefi {
            x += &format!(
                "    <firmware>\n      <feature enabled='{0}' name='enrolled-keys'/>\n      <feature enabled='{0}' name='secure-boot'/>\n    </firmware>\n",
                if self.secure_boot { "yes" } else { "no" }
            );
            if self.secure_boot {
                x += "    <loader secure='yes'/>\n";
            }
        }
        if !per_dev_boot {
            let order = if self.boot.is_empty() { vec!["hd".to_string(), "cdrom".to_string()] } else { self.boot.clone() };
            for b in order {
                if ["hd", "cdrom", "network", "fd"].contains(&b.as_str()) {
                    x += &format!("    <boot dev='{b}'/>\n");
                }
            }
        }
        x += &format!("    <bootmenu enable='{}'/>\n  </os>\n", if self.boot_menu { "yes" } else { "no" });

        // --- features
        x += "  <features>\n    <acpi/>\n    <apic/>\n";
        if self.secure_boot {
            x += "    <smm state='on'/>\n";
        }
        if kvm && (self.hyperv || self.os_type == "windows") {
            x += "    <hyperv mode='custom'>\n      <relaxed state='on'/>\n      <vapic state='on'/>\n      <spinlocks state='on' retries='8191'/>\n      <vpindex state='on'/>\n      <synic state='on'/>\n      <stimer state='on'/>\n      <frequencies state='on'/>\n    </hyperv>\n";
        }
        if !self.pci.is_empty() {
            x += "    <kvm><hidden state='on'/></kvm>\n";
        }
        x += "    <vmport state='off'/>\n  </features>\n";

        // --- cpu
        let mut mode = match self.cpu_mode.as_str() { "host-model" => "host-model", "qemu64" => "custom", _ => "host-passthrough" };
        if !kvm {
            mode = "maximum"; // host-passthrough n'existe qu'avec KVM
        }
        if mode == "custom" {
            x += "  <cpu mode='custom' match='exact' check='none'>\n    <model fallback='forbid'>qemu64</model>\n";
        } else {
            x += &format!("  <cpu mode='{mode}' check='none' migratable='on'>\n");
        }
        x += &format!(
            "    <topology sockets='{}' dies='1' clusters='1' cores='{}' threads='{}'/>\n",
            self.sockets.max(1), self.cores.max(1), self.threads.max(1)
        );
        if self.nested_virt && mode != "custom" {
            x += "    <feature policy='require' name='vmx'/>\n";
        }
        x += "  </cpu>\n";

        // --- clock
        let clock = if self.clock == "localtime" || (self.os_type == "windows" && self.clock != "utc") { "localtime" } else { "utc" };
        x += &format!("  <clock offset='{clock}'>\n    <timer name='rtc' tickpolicy='catchup'/>\n    <timer name='pit' tickpolicy='delay'/>\n    <timer name='hpet' present='no'/>\n");
        if kvm && self.os_type == "windows" {
            x += "    <timer name='hypervclock' present='yes'/>\n";
        }
        x += &format!("  </clock>\n  <on_poweroff>destroy</on_poweroff>\n  <on_reboot>restart</on_reboot>\n  <on_crash>{}</on_crash>\n",
            if self.on_crash == "destroy" { "destroy" } else { "restart" });
        x += "  <pm><suspend-to-mem enabled='no'/><suspend-to-disk enabled='no'/></pm>\n";

        // --- devices
        x += "  <devices>\n    <emulator>/usr/bin/qemu-system-x86_64</emulator>\n";
        let mut counters = [0u8; 4];
        let mut has_scsi = false;
        for d in &self.disks {
            let dev = target_dev(&d.bus, &mut counters);
            if d.bus == "scsi" { has_scsi = true; }
            let discard = if d.discard { " discard='unmap'" } else { "" };
            if d.passthrough {
                x += &format!(
                    "    <disk type='block' device='disk'>\n      <driver name='qemu' type='raw' cache='none' io='native'{discard}/>\n      <source dev='{}'/>\n      <target dev='{dev}' bus='{}'/>\n",
                    esc(&d.path), esc(&d.bus)
                );
            } else {
                let fmt = if d.format == "raw" { "raw" } else { "qcow2" };
                x += &format!(
                    "    <disk type='file' device='disk'>\n      <driver name='qemu' type='{fmt}' cache='{}'{discard}/>\n      <source file='{}'/>\n      <target dev='{dev}' bus='{}'/>\n",
                    esc(&d.cache), esc(&d.path), esc(&d.bus)
                );
            }
            if let Some(o) = d.boot_order { x += &format!("      <boot order='{o}'/>\n"); }
            x += "    </disk>\n";
        }
        for c in &self.cdroms {
            let dev = target_dev(&c.bus, &mut counters);
            x += "    <disk type='file' device='cdrom'>\n      <driver name='qemu' type='raw'/>\n";
            if let Some(iso) = c.iso.as_ref().filter(|s| !s.is_empty()) {
                x += &format!("      <source file='{}'/>\n", esc(iso));
            }
            x += &format!("      <target dev='{dev}' bus='{}'/>\n      <readonly/>\n", esc(&c.bus));
            if let Some(o) = c.boot_order { x += &format!("      <boot order='{o}'/>\n"); }
            x += "    </disk>\n";
        }
        if has_scsi {
            x += "    <controller type='scsi' model='virtio-scsi'/>\n";
        }
        x += "    <controller type='usb' model='qemu-xhci' ports='15'/>\n";
        if machine == "q35" {
            x += "    <controller type='pci' model='pcie-root'/>\n";
            for _ in 0..8 {
                x += "    <controller type='pci' model='pcie-root-port'/>\n";
            }
        }
        for n in &self.nics {
            let model = esc(&n.model);
            match n.mode.as_str() {
                "bridged" => x += &format!("    <interface type='bridge'>\n      <source bridge='{}'/>\n", esc(&n.bridge)),
                _ => x += &format!("    <interface type='network'>\n      <source network='{}'/>\n", esc(&n.network)),
            }
            x += &format!("      <mac address='{}'/>\n      <model type='{model}'/>\n", esc(&n.mac));
            if !n.connected {
                x += "      <link state='down'/>\n";
            }
            if let Some(o) = n.boot_order { x += &format!("      <boot order='{o}'/>\n"); }
            x += "    </interface>\n";
        }
        x += "    <serial type='pty'><target port='0'/></serial>\n    <console type='pty'><target type='serial' port='0'/></console>\n";
        x += "    <channel type='unix'><target type='virtio' name='org.qemu.guest_agent.0'/></channel>\n";
        x += "    <input type='tablet' bus='usb'/>\n    <input type='keyboard' bus='ps2'/>\n    <input type='mouse' bus='ps2'/>\n";
        if self.display != "none" {
            // VNC est toujours présent pour la console web (noVNC)
            x += "    <graphics type='vnc' port='-1' autoport='yes' listen='127.0.0.1'>\n      <listen type='address' address='127.0.0.1'/>\n    </graphics>\n";
            if self.display == "spice" && qemu_module("ui-spice-core") {
                x += "    <channel type='spicevmc'><target type='virtio' name='com.redhat.spice.0'/></channel>\n";
                x += &format!("    <graphics type='spice' autoport='yes' listen='0.0.0.0' passwd='{}'>\n      <listen type='address' address='0.0.0.0'/>\n      <image compression='off'/>\n    </graphics>\n", esc(&self.spice_password));
                x += "    <redirdev bus='usb' type='spicevmc'/>\n    <redirdev bus='usb' type='spicevmc'/>\n";
            }
        }
        let mut video = match self.video.as_str() { "qxl" | "vga" | "bochs" | "cirrus" | "none" | "ramfb" => self.video.as_str(), _ => "virtio" };
        // Debian 13 range QXL/SPICE dans un module à part : sans lui, carte VGA standard
        if video == "qxl" && !qemu_module("hw-display-qxl") {
            video = "vga";
        }
        if video == "qxl" {
            let ram = self.vram_mb.max(16) * 1024 * 4;
            x += &format!("    <video><model type='qxl' ram='{ram}' vram='{}' vgamem='16384' heads='1' primary='yes'/></video>\n", self.vram_mb.max(16) * 1024 * 4);
        } else if video == "vga" || video == "cirrus" || video == "bochs" {
            x += &format!("    <video><model type='{video}' vram='{}' heads='1' primary='yes'/></video>\n", self.vram_mb.max(16) * 1024);
        } else if video != "none" {
            x += &format!("    <video><model type='{video}' heads='1' primary='yes'/></video>\n");
        }
        if !self.sound.is_empty() && self.sound != "none" {
            x += &format!("    <sound model='{}'/>\n    <audio id='1' type='none'/>\n", esc(&self.sound));
        }
        if self.tpm {
            x += "    <tpm model='tpm-crb'>\n      <backend type='emulator' version='2.0'/>\n    </tpm>\n";
        }
        for u in &self.usb {
            x += &format!(
                "    <hostdev mode='subsystem' type='usb' managed='yes'>\n      <source startupPolicy='optional'>\n        <vendor id='0x{}'/>\n        <product id='0x{}'/>\n      </source>\n    </hostdev>\n",
                esc(u.vendor.trim_start_matches("0x")), esc(u.product.trim_start_matches("0x"))
            );
        }
        for p in &self.pci {
            if let Some((dom, bus, slot, func)) = parse_pci(&p.address) {
                x += &format!(
                    "    <hostdev mode='subsystem' type='pci' managed='yes'>\n      <source>\n        <address domain='0x{dom}' bus='0x{bus}' slot='0x{slot}' function='0x{func}'/>\n      </source>\n      <rom bar='{}'/>\n    </hostdev>\n",
                    if p.rom_bar { "on" } else { "off" }
                );
            }
        }
        if self.balloon {
            x += "    <memballoon model='virtio'/>\n";
        } else {
            x += "    <memballoon model='none'/>\n";
        }
        x += "    <rng model='virtio'><backend model='random'>/dev/urandom</backend></rng>\n";
        if self.watchdog {
            x += "    <watchdog model='i6300esb' action='reset'/>\n";
        }
        x += "  </devices>\n</domain>\n";
        x
    }
}

/// "0000:01:00.0" -> ("0000","01","00","0")
pub fn parse_pci(a: &str) -> Option<(String, String, String, String)> {
    let a = if a.matches(':').count() == 1 { format!("0000:{a}") } else { a.to_string() };
    let (dom, rest) = a.split_once(':')?;
    let (bus, rest) = rest.split_once(':')?;
    let (slot, func) = rest.split_once('.')?;
    let hex = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_hexdigit());
    if hex(dom) && hex(bus) && hex(slot) && hex(func) {
        Some((dom.into(), bus.into(), slot.into(), func.into()))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn xml_basic() {
        let mut c: VmConfig = serde_json::from_value(serde_json::json!({
            "name": "test", "disks": [{"size_gb": 20, "path": "/DATA/VMs/test/disk0.qcow2"}],
            "cdroms": [{"iso": "/DATA/ISOs/debian.iso"}],
            "nics": [{"mode": "nat"}, {"mode": "bridged"}],
            "tpm": true, "secure_boot": true, "os_type": "windows",
            "pci": [{"address": "01:00.0"}], "usb": [{"vendor": "046d", "product": "c52b"}]
        })).unwrap();
        c.normalize();
        let x = c.to_xml();
        assert!(x.contains("<source network='default'/>"));
        assert!(x.contains("<source bridge='br0'/>"));
        assert!(x.contains("bus='0x01'"));
        assert!(x.contains("tpm-crb"));
        assert!(x.contains("target dev='vda'"));
        assert!(x.contains("target dev='sda'"));
    }
}

/// Module QEMU présent ? (Debian découpe QEMU : qxl, spice… dans qemu-system-modules-spice)
pub fn qemu_module(name: &str) -> bool {
    let dirs = ["/usr/lib/x86_64-linux-gnu/qemu", "/usr/lib/qemu", "/usr/lib64/qemu"];
    let found = dirs.iter().any(|d| std::path::Path::new(&format!("{d}/{name}.so")).exists());
    // sans dossier de modules (QEMU compilé d'un bloc), on suppose que tout est inclus
    found || !dirs.iter().any(|d| std::path::Path::new(d).is_dir())
}
