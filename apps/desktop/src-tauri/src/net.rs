//! Определение сетевых адресов компьютера, по которым телефоны могут достучаться до сервера.

use serde::Serialize;
use std::net::{IpAddr, Ipv4Addr};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetAddress {
    pub iface: String,
    /// Понятное название для учителя: «Wi‑Fi», «Кабель», «Точка доступа», «VPN»…
    pub label: String,
    pub ip: String,
    pub url: String,
}

/// IPv4-адреса компьютера, самый вероятный адрес Wi‑Fi сети — первым.
/// VPN и виртуальные сети (Docker, виртуальные машины) телефонам не нужны —
/// они показываются, только если других сетей нет.
pub fn addresses(port: u16) -> Vec<NetAddress> {
    let mut list: Vec<(i32, String, Ipv4Addr)> = local_ip_address::list_afinet_netifas()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(iface, ip)| match ip {
            IpAddr::V4(v4) if !v4.is_loopback() && !v4.is_link_local() => Some((iface, v4)),
            _ => None,
        })
        .map(|(iface, ip)| (score(&iface, ip), iface, ip))
        .collect();

    list.sort_by(|a, b| b.0.cmp(&a.0).then(a.2.cmp(&b.2)));
    list.dedup_by(|a, b| a.2 == b.2);

    if list.iter().any(|(_, iface, ip)| !is_virtual(iface, *ip)) {
        list.retain(|(_, iface, ip)| !is_virtual(iface, *ip));
    }

    list.into_iter()
        .map(|(_, iface, ip)| NetAddress {
            url: format!("http://{ip}:{port}"),
            label: label(&iface, ip).to_string(),
            ip: ip.to_string(),
            iface,
        })
        .collect()
}

const VIRTUAL: [&str; 12] = [
    "utun", "docker", "vboxnet", "vmnet", "virtualbox", "vethernet", "hyper-v", "vmware",
    "zerotier", "tailscale", "bridge", "awdl",
];

/// VPN-туннель, виртуальная машина или контейнер — не сеть класса.
fn is_virtual(iface: &str, ip: Ipv4Addr) -> bool {
    let name = iface.to_lowercase();
    let [a, b, ..] = ip.octets();
    VIRTUAL.iter().any(|v| name.contains(v))
        || (a == 100 && (64..=127).contains(&b)) // CGNAT: Tailscale и подобные
        || (a == 198 && (b == 18 || b == 19)) // «фейковые» адреса прокси (Clash и т.п.)
}

/// Название сети для учителя.
fn label(iface: &str, ip: Ipv4Addr) -> &'static str {
    let name = iface.to_lowercase();
    if is_virtual(iface, ip) {
        if name.contains("utun") || name.contains("tailscale") || name.contains("zerotier") || ip.octets()[0] == 198 {
            "VPN"
        } else {
            "Виртуальная сеть"
        }
    } else if name.contains("hotspot") || name.contains("local area connection*") || name.starts_with("bridge100") {
        "Точка доступа"
    } else if name == "en0" || name.contains("wi-fi") || name.contains("wlan") || name.contains("беспровод") || name.contains("wireless") {
        "Wi‑Fi"
    } else if name.contains("ethernet") || name.starts_with("en") || name.starts_with("eth") {
        "Кабель"
    } else {
        "Сеть"
    }
}

/// Чем выше балл, тем вероятнее, что это адрес в локальной сети класса.
fn score(iface: &str, ip: Ipv4Addr) -> i32 {
    let name = iface.to_lowercase();
    let mut s = 0;

    let [a, b, ..] = ip.octets();
    if a == 192 && b == 168 {
        s += 30;
    } else if a == 10 || (a == 172 && (16..=31).contains(&b)) {
        s += 20;
    } else if a == 100 && (64..=127).contains(&b) {
        s -= 30; // CGNAT: Tailscale и подобные VPN
    }

    // macOS: en0 — обычно Wi‑Fi; Windows: «Wi‑Fi», «Беспроводная сеть».
    if name == "en0" || name.contains("wi-fi") || name.contains("wlan") || name.contains("беспровод") {
        s += 15;
    }
    if name.contains("hotspot") || name.contains("local area connection*") {
        s += 10; // мобильный хот-спот Windows
    }

    const VIRTUAL: [&str; 12] = [
        "utun", "docker", "vboxnet", "vmnet", "virtualbox", "vethernet", "hyper-v", "vmware",
        "zerotier", "tailscale", "bridge", "awdl",
    ];
    if VIRTUAL.iter().any(|v| name.contains(v)) {
        s -= 50;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wifi_beats_virtual_and_vpn() {
        let wifi = score("en0", Ipv4Addr::new(192, 168, 1, 10));
        assert!(wifi > score("utun3", Ipv4Addr::new(10, 8, 0, 2)));
        assert!(wifi > score("Tailscale", Ipv4Addr::new(100, 101, 1, 1)));
        assert!(wifi > score("vEthernet (WSL)", Ipv4Addr::new(172, 20, 0, 1)));
        assert!(score("Wi-Fi", Ipv4Addr::new(10, 0, 0, 5)) > score("docker0", Ipv4Addr::new(172, 17, 0, 1)));
    }

    #[test]
    fn virtual_networks_are_recognized() {
        assert!(is_virtual("utun121", Ipv4Addr::new(198, 18, 0, 1)));
        assert!(is_virtual("en5", Ipv4Addr::new(198, 18, 0, 1)));
        assert!(is_virtual("Tailscale", Ipv4Addr::new(100, 90, 1, 1)));
        assert!(!is_virtual("en0", Ipv4Addr::new(192, 168, 1, 73)));
        assert_eq!(label("en0", Ipv4Addr::new(192, 168, 1, 73)), "Wi‑Fi");
        assert_eq!(label("utun121", Ipv4Addr::new(198, 18, 0, 1)), "VPN");
        assert_eq!(label("Ethernet 2", Ipv4Addr::new(10, 0, 0, 2)), "Кабель");
        assert_eq!(label("Local Area Connection* 10", Ipv4Addr::new(192, 168, 137, 1)), "Точка доступа");
    }

    #[test]
    fn lists_real_addresses() {
        for a in addresses(8765) {
            println!("{} ({}) {} {}", a.label, a.iface, a.ip, a.url);
        }
    }
}
